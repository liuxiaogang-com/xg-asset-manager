use super::{Info, Kind, kind};
use anyhow::{Context, Result, bail, ensure};
use image::DynamicImage;
use std::{
    env,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(crate) fn tool(name: &str) -> Option<PathBuf> {
    let name = format!("{}{}", name, env::consts::EXE_SUFFIX);
    let dir = env::current_exe().ok()?.parent()?.to_owned();
    [dir.join("tools"), dir]
        .into_iter()
        .chain(env::split_paths(&env::var_os("PATH").unwrap_or_default()))
        .filter(|d| d.is_absolute())
        .map(|d| d.join(&name))
        .find(|p| p.is_file())
}

fn command(name: &str) -> Result<Command> {
    let exe = tool(name).with_context(|| format!("{name} not installed"))?;
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.stdin(Stdio::null()).args(["-v", "error"]);
    if name == "ffmpeg" {
        cmd.args(["-nostdin", "-filter_threads", "1", "-threads", "2"]);
    }
    // Only standalone local sources. Refuse concat scripts, playlists and remote protocols.
    cmd.args(["-protocol_whitelist","file", "-format_whitelist",
        "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,asf,flv,mpegts,mpeg,mpegvideo,mxf,ogg,rm,mp3,wav,flac,aac,aiff,amr,ape,ac3,psd_pipe,exr_pipe,jpegxl_pipe,tiff_pipe,image2pipe"]);
    Ok(cmd)
}

fn run(cmd: &mut Command, timeout: u64) -> Result<Vec<u8>> {
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let out = child.stdout.take().context("Missing stdout")?;
    let errors = child.stderr.take().context("Missing stderr")?;
    // Drain both pipes while polling. Invalid inputs must not block an indexing worker forever.
    thread::scope(|scope| {
        let stdout = scope.spawn(move || {
            let mut data = Vec::new();
            out.take(64 << 20).read_to_end(&mut data)?;
            Ok::<_, std::io::Error>(data)
        });
        let stderr = scope.spawn(move || {
            let mut log = Vec::new();
            let mut source = errors.take(4096);
            source.read_to_end(&mut log)?;
            std::io::copy(&mut source.into_inner(), &mut std::io::sink())?;
            Ok::<_, std::io::Error>(log)
        });
        let start = Instant::now();
        let status = loop {
            if let Some(code) = child.try_wait()? {
                break code;
            }
            if start.elapsed().as_secs() > timeout {
                child.kill()?;
                child.wait()?;
                bail!("Decoder timed out");
            }
            thread::sleep(Duration::from_millis(8));
        };
        let data = stdout
            .join()
            .map_err(|_| anyhow::anyhow!("Decoder pipe closed"))??;
        let log = stderr
            .join()
            .map_err(|_| anyhow::anyhow!("Decoder pipe closed"))??;
        ensure!(
            status.success(),
            "Decoder {status}: {}",
            String::from_utf8_lossy(&log).trim()
        );
        Ok(data)
    })
}

fn metadata(path: &Path) -> Result<serde_json::Value> {
    let mut cmd = command("ffprobe")?;
    cmd.args([
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=width,height,duration,avg_frame_rate,r_frame_rate:stream_side_data=rotation:format=duration",
        "-of",
        "json",
        "-i",
    ])
    .arg(std::path::absolute(path)?);
    Ok(serde_json::from_slice(&run(&mut cmd, 15)?)?)
}

#[cfg(feature = "desktop")]
pub(crate) fn frame_rate(path: &Path) -> Option<f64> {
    let data = metadata(path).ok()?;
    ["avg_frame_rate", "r_frame_rate"].iter().find_map(|key| {
        let (a, b) = data["streams"][0][*key].as_str()?.split_once('/')?;
        let fps = a.parse::<f64>().ok()? / b.parse::<f64>().ok()?;
        (fps.is_finite() && fps > 0.).then_some(fps)
    })
}

pub(crate) fn probe(path: &Path) -> Result<Info> {
    let data = metadata(path)?;
    let stream = &data["streams"][0];
    let mut width = stream["width"].as_u64().unwrap_or(0) as u32;
    let mut height = stream["height"].as_u64().unwrap_or(0) as u32;
    if stream["side_data_list"][0]["rotation"]
        .as_i64()
        .unwrap_or_default()
        % 180
        != 0
    {
        std::mem::swap(&mut width, &mut height);
    }
    if kind(path) == Kind::Audio {
        width = 0;
        height = 0;
    }
    let duration = data["format"]["duration"]
        .as_str()
        .or_else(|| stream["duration"].as_str())
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.)
        .unwrap_or_default();
    Ok(Info {
        width,
        height,
        duration,
    })
}

pub(crate) fn still(path: &Path, time: Option<f64>, max: u32) -> Result<DynamicImage> {
    let mut cmd = command("ffmpeg")?;
    if let Some(seconds) = time {
        cmd.args(["-ss", &seconds.to_string()]);
    }
    cmd.arg("-i")
        .arg(std::path::absolute(path)?)
        .args(["-an", "-frames:v", "1"]);
    if max > 0 {
        cmd.args([
            "-vf",
            &format!("scale={max}:{max}:force_original_aspect_ratio=decrease"),
        ]);
    }
    cmd.args([
        "-threads",
        "1",
        "-f",
        "image2pipe",
        "-c:v",
        "mjpeg",
        "-q:v",
        "2",
        "pipe:1",
    ]);
    Ok(image::load_from_memory(&run(&mut cmd, 20)?)?)
}

#[cfg(feature = "desktop")]
pub(crate) fn waveform(path: &Path, duration: f64) -> Result<Vec<u8>> {
    // Bound the PCM proxy on long recordings, while preserving time alignment.
    let rate = (12_000_000. / duration.max(1.)).clamp(1000., 16000.) as u32;
    let mut cmd = command("ffmpeg")?;
    cmd.arg("-i").arg(std::path::absolute(path)?).args([
        "-map",
        "0:a:0",
        "-vn",
        "-ac",
        "1",
        "-ar",
        &rate.to_string(),
        "-f",
        "s16le",
        "-c:a",
        "pcm_s16le",
        "pipe:1",
    ]);
    run(&mut cmd, 60)
}

pub(crate) fn wave(path: &Path, max: u32) -> Result<DynamicImage> {
    let mut cmd = command("ffmpeg")?;
    let width = max.max(8);
    let height = width / 2;
    let filter = format!(
        "aformat=channel_layouts=mono,aresample=8000,showwavespic=s={width}x{height}:colors=0x7FC9C4:scale=sqrt"
    );
    cmd.args(["-t", "1800", "-i"])
        .arg(std::path::absolute(path)?)
        .args([
            "-filter_complex",
            &filter,
            "-frames:v",
            "1",
            "-threads",
            "1",
            "-c:v",
            "mjpeg",
            "-q:v",
            "2",
            "-f",
            "image2pipe",
            "pipe:1",
        ]);
    Ok(image::load_from_memory(&run(&mut cmd, 20)?)?)
}

pub(crate) fn clip(path: &Path, start: f64, end: f64, output: &Path, audio: bool) -> Result<()> {
    let mut cmd = command("ffmpeg")?;
    cmd.args(["-ss", &start.to_string(), "-i"])
        .arg(std::path::absolute(path)?)
        .args(["-t", &(end - start).to_string(), "-map_metadata", "-1"]);
    if audio {
        cmd.args(["-map", "0:a:0", "-vn", "-c:a", "pcm_s16le"]);
    } else {
        cmd.args([
            "-map",
            "0:v:0",
            "-map",
            "0:a:0?",
            "-c:v",
            "libx264",
            "-threads",
            "4",
            "-preset",
            "veryfast",
            "-crf",
            "17",
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movflags",
            "+faststart",
        ]);
    }
    cmd.arg("-y").arg(output);
    run(&mut cmd, 7200)?;
    Ok(())
}
