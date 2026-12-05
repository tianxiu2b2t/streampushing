use std::time::{Duration, Instant};

use anyhow::{Context as _, anyhow};
use ffmpeg::filter;
use ffmpeg::{ChannelLayout, Packet, codec, format, frame, media};
use ffmpeg_next as ffmpeg;

use crate::playlist::Track;

#[derive(Clone, Debug)]
pub struct AudioProfile {
    pub sample_rate: u32,
    /// 1 = 单声道，2 = 立体声。
    pub channels: i32,
    pub bitrate: usize,
}

impl Default for AudioProfile {
    fn default() -> Self {
        Self {
            sample_rate: 44_100,
            channels: 2,
            bitrate: 128_000,
        }
    }
}

/// 把任意音频文件持续转成 MP3 帧，供 HTTP 广播。
///
/// 编码器在多个文件之间复用，避免切歌时重建导致的间隙。
pub struct Transcoder {
    encoder: codec::encoder::Audio,
    profile: AudioProfile,
    layout: ChannelLayout,
    pts: i64,
}

impl Transcoder {
    pub fn new(profile: AudioProfile) -> anyhow::Result<Self> {
        let codec = ffmpeg::encoder::find_by_name("libmp3lame")
            .ok_or_else(|| anyhow!("libmp3lame encoder not found in this FFmpeg build"))?;

        let spec = codec.audio()?;
        let sample_format = spec
            .formats()
            .and_then(|mut formats| formats.next())
            .ok_or_else(|| anyhow!("libmp3lame reports no supported sample formats"))?;

        let layout = match profile.channels {
            1 => ChannelLayout::MONO,
            _ => ChannelLayout::STEREO,
        };

        let context = codec::context::Context::new_with_codec(codec);
        let mut builder = context.encoder().audio()?;

        builder.set_rate(profile.sample_rate as i32);
        builder.set_channel_layout(layout);
        builder.set_format(sample_format);
        builder.set_bit_rate(profile.bitrate);
        builder.set_time_base((1, profile.sample_rate as i32));

        let encoder = builder.open_as(codec)?;

        Ok(Self {
            encoder,
            profile,
            layout,
            pts: 0,
        })
    }

    pub fn profile(&self) -> &AudioProfile {
        &self.profile
    }

    /// 没有内容可播时输出静音 MP3，避免客户端因为长时间无数据而断开。
    pub fn silence(
        &mut self,
        seconds: f64,
        mut on_packet: impl FnMut(&[u8]),
    ) -> anyhow::Result<()> {
        let rate = self.profile.sample_rate as f64;
        let frame_size = match self.encoder.frame_size() {
            0 => 1152,
            size => size as usize,
        };
        let format = self.encoder.format();
        let mut remaining = (seconds * rate).round() as usize;

        while remaining >= frame_size {
            let mut frame = frame::Audio::new(format, frame_size, self.layout);
            for plane in 0..frame.planes() {
                frame.data_mut(plane).fill(0);
            }

            frame.set_pts(Some(self.pts));
            self.pts += frame_size as i64;
            self.encoder.send_frame(&frame)?;

            let mut packet = Packet::empty();
            while self.encoder.receive_packet(&mut packet).is_ok() {
                if let Some(data) = packet.data() {
                    on_packet(data);
                }
            }

            remaining -= frame_size;
        }

        Ok(())
    }

    /// 解码整个文件并按实时节奏回调 MP3 字节。回调中拿到的是完整帧边界数据。
    pub fn transcode(
        &mut self,
        track: &Track,
        start_seconds: Option<f64>,
        mut on_packet: impl FnMut(&[u8]) -> bool,
    ) -> anyhow::Result<u64> {
        let mut input = format::input(&track.path)
            .with_context(|| format!("open input {}", track.path.display()))?;

        let stream = input
            .streams()
            .best(media::Type::Audio)
            .ok_or_else(|| anyhow!("no audio stream in {}", track.path.display()))?;
        let stream_index = stream.index();
        let parameters = stream.parameters();

        let context = codec::context::Context::from_parameters(parameters.clone())?;
        let mut decoder = context.decoder().audio()?;
        decoder.set_parameters(parameters)?;

        if let Some(seconds) = start_seconds
            && seconds > 0.0
        {
            let timestamp = (seconds * f64::from(ffmpeg::ffi::AV_TIME_BASE)) as i64;
            input
                .seek(timestamp, ..timestamp)
                .map_err(|err| anyhow!("seek to {seconds}s failed: {err}"))?;
            decoder.flush();
        }

        let mut graph = self.build_graph(&decoder)?;

        let start = Instant::now();
        let mut emitted: u64 = 0;

        let mut decoded = frame::Audio::empty();
        for (stream, packet) in input.packets() {
            if stream.index() != stream_index {
                continue;
            }

            if let Err(err) = decoder.send_packet(&packet) {
                anyhow::bail!("send packet to decoder: {err}");
            }

            while decoder.receive_frame(&mut decoded).is_ok() {
                let (samples, keep_going) =
                    self.push_decoded(&mut graph, &decoded, &mut on_packet)?;
                emitted += samples;
                pace(start, emitted, self.profile.sample_rate);
                if !keep_going {
                    return Ok(emitted);
                }
            }
        }

        let _ = decoder.send_eof();
        while decoder.receive_frame(&mut decoded).is_ok() {
            let (samples, keep_going) = self.push_decoded(&mut graph, &decoded, &mut on_packet)?;
            emitted += samples;
            pace(start, emitted, self.profile.sample_rate);
            if !keep_going {
                return Ok(emitted);
            }
        }

        // 起点超过文件尾部：没有任何采样，直接结束，避免送去短帧触发编码器错误。
        if emitted == 0 {
            std::thread::sleep(Duration::from_millis(200));
            return Ok(0);
        }

        {
            let mut input = graph
                .get("in")
                .ok_or_else(|| anyhow!("missing filter input"))?;
            let mut source = input.source();
            source.flush()?;
        }

        let mut filtered = frame::Audio::empty();
        loop {
            let got = {
                let mut output = graph
                    .get("out")
                    .ok_or_else(|| anyhow!("missing filter output"))?;
                let mut sink = output.sink();
                sink.frame(&mut filtered).is_ok()
            };
            if !got {
                break;
            }

            // libmp3lame 要求固定帧长；尾部不足一帧的采样直接丢弃（< 26ms）。
            let frame_size = self.encoder.frame_size() as usize;
            if frame_size > 0 && filtered.samples() < frame_size {
                break;
            }

            if !self.encode_filtered(&mut filtered, &mut on_packet)? {
                return Ok(emitted);
            }
        }

        Ok(emitted)
    }

    fn build_graph(&self, decoder: &codec::decoder::Audio) -> anyhow::Result<filter::Graph> {
        let mut graph = filter::Graph::new();

        let args = format!(
            "time_base={}:sample_rate={}:sample_fmt={}:channel_layout=0x{:x}",
            decoder.time_base(),
            decoder.rate(),
            decoder.format().name(),
            decoder.channel_layout().bits(),
        );

        let source = filter::find("abuffer").ok_or_else(|| anyhow!("abuffer filter missing"))?;
        let sink = filter::find("abuffersink").ok_or_else(|| anyhow!("abuffersink missing"))?;

        graph.add(&source, "in", &args)?;
        graph.add(&sink, "out", "")?;

        {
            let mut output = graph
                .get("out")
                .ok_or_else(|| anyhow!("missing filter sink"))?;

            if let Some(codec) = self.encoder.codec()
                && !codec
                    .capabilities()
                    .contains(codec::capabilities::Capabilities::VARIABLE_FRAME_SIZE)
            {
                output.sink().set_frame_size(self.encoder.frame_size());
            }
        }

        let layout = match self.profile.channels {
            1 => "mono",
            _ => "stereo",
        };
        let spec = format!(
            "aresample={rate},aformat=sample_rates={rate}:sample_fmts={fmt}:channel_layouts={layout}",
            rate = self.profile.sample_rate,
            fmt = self.encoder.format().name(),
        );

        graph.output("in", 0)?.input("out", 0)?.parse(&spec)?;
        graph.validate()?;

        Ok(graph)
    }

    fn push_decoded(
        &mut self,
        graph: &mut filter::Graph,
        decoded: &frame::Audio,
        on_packet: &mut dyn FnMut(&[u8]) -> bool,
    ) -> anyhow::Result<(u64, bool)> {
        {
            let mut input = graph
                .get("in")
                .ok_or_else(|| anyhow!("missing filter input"))?;
            let mut source = input.source();
            source.add(decoded)?;
        }

        let mut filtered = frame::Audio::empty();
        let mut samples = 0u64;

        loop {
            let got = {
                let mut output = graph
                    .get("out")
                    .ok_or_else(|| anyhow!("missing filter output"))?;
                let mut sink = output.sink();
                sink.frame(&mut filtered).is_ok()
            };

            if !got {
                break;
            }

            samples += filtered.samples() as u64;
            if !self.encode_filtered(&mut filtered, on_packet)? {
                return Ok((samples, false));
            }
        }

        Ok((samples, true))
    }

    fn encode_filtered(
        &mut self,
        filtered: &mut frame::Audio,
        on_packet: &mut dyn FnMut(&[u8]) -> bool,
    ) -> anyhow::Result<bool> {
        filtered.set_pts(Some(self.pts));
        self.pts += filtered.samples() as i64;

        self.encoder.send_frame(filtered)?;

        let mut packet = Packet::empty();
        while self.encoder.receive_packet(&mut packet).is_ok() {
            if let Some(data) = packet.data()
                && !on_packet(data)
            {
                return Ok(false);
            }
        }

        Ok(true)
    }
}

fn pace(start: Instant, samples: u64, rate: u32) {
    if rate == 0 {
        return;
    }

    let target = Duration::from_secs_f64(samples as f64 / rate as f64);
    let elapsed = start.elapsed();

    if target > elapsed {
        std::thread::sleep(target - elapsed);
    }
}
