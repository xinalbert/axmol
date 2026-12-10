//! Streams rendered frames to a cancellable `FFmpeg` process.

use std::{
    io::{Read, Seek, SeekFrom},
    path::Path,
    process::{ChildStdin, Command, Stdio},
    thread,
    time::Duration,
};

use tempfile::{NamedTempFile, TempPath};

use crate::jobs::Cancellation;

pub(super) fn encode(
    program: &Path,
    destination: &Path,
    size: [u32; 2],
    fps: [u32; 2],
    cancel: &Cancellation,
    produce: impl FnOnce(ChildStdin) -> Result<(), String> + Send,
) -> Result<TempPath, String> {
    cancel.check()?;
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let output = NamedTempFile::new_in(parent)
        .map_err(|error| {
            format!(
                "could not create temporary MP4 in {}: {error}",
                parent.display()
            )
        })?
        .into_temp_path();
    let mut diagnostics = tempfile::tempfile().map_err(|error| error.to_string())?;
    let stderr = diagnostics.try_clone().map_err(|error| error.to_string())?;
    let mut child = Command::new(program)
        .args([
            "-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-f", "rawvideo",
            "-pixel_format", "rgba", "-video_size", &format!("{}x{}", size[0], size[1]),
            "-framerate", &format!("{}/{}", fps[0], fps[1]), "-i", "pipe:0", "-an", "-c:v",
            "libx264", "-crf", "18", "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-f", "mp4",
        ])
        .arg(output.as_os_str())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(stderr)
        .spawn()
        .map_err(|error| format!("could not start FFmpeg ({}): {error}; install FFmpeg with libx264 or use --ffmpeg PATH", program.display()))?;
    let input = child.stdin.take().expect("FFmpeg stdin was piped");
    let (rendered, status) = thread::scope(|scope| -> Result<_, String> {
        let worker = thread::Builder::new()
            .name("axmol-video-render".into())
            .spawn_scoped(scope, move || produce(input));
        let mut producer = match worker {
            Ok(worker) => Some(worker),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("could not start video renderer: {error}"));
            }
        };
        let join = |worker: thread::ScopedJoinHandle<'_, Result<(), String>>| {
            worker
                .join()
                .unwrap_or_else(|_| Err("video renderer stopped unexpectedly".into()))
        };
        let mut rendered = Ok(());
        let status = loop {
            if producer
                .as_ref()
                .is_some_and(thread::ScopedJoinHandle::is_finished)
                && let Some(worker) = producer.take()
            {
                rendered = join(worker);
            }
            if cancel.is_cancelled() || rendered.is_err() {
                let _ = child.kill();
                break child.wait();
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Err(error) => break Err(error),
            }
        };
        if status.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(worker) = producer {
            rendered = join(worker);
        }
        Ok((rendered, status))
    })?;
    cancel.check()?;
    let status = status.map_err(|error| error.to_string())?;
    if !status.success() {
        let length = diagnostics.metadata().map_or(0, |info| info.len());
        let _ = diagnostics.seek(SeekFrom::Start(length.saturating_sub(8192)));
        let mut tail = Vec::new();
        let _ = diagnostics.take(8192).read_to_end(&mut tail);
        let message = String::from_utf8_lossy(&tail);
        if !message.trim().is_empty() {
            return Err(format!("FFmpeg exited with {status}: {}", message.trim()));
        }
        rendered?;
        return Err(format!("FFmpeg exited with {status}"));
    }
    rendered?;
    if std::fs::metadata(&output)
        .map_err(|error| error.to_string())?
        .len()
        == 0
    {
        return Err("FFmpeg exited without writing an MP4".into());
    }
    Ok(output)
}

#[cfg(all(test, unix))]
mod tests {
    use std::{fs, io::Write as _, os::unix::fs::PermissionsExt, sync::mpsc, time::Instant};

    use super::*;

    #[test]
    fn cancellation_interrupts_a_blocked_pipe_and_keeps_existing_output() {
        let directory = tempfile::tempdir().unwrap();
        let ffmpeg = directory.path().join("blocked-encoder");
        fs::write(&ffmpeg, "#!/bin/sh\nexec /bin/sleep 15\n").unwrap();
        fs::set_permissions(&ffmpeg, fs::Permissions::from_mode(0o700)).unwrap();
        let destination = directory.path().join("existing.mp4");
        fs::write(&destination, b"existing output").unwrap();
        let (ready, rendering) = mpsc::channel();
        let cancel = Cancellation::default();
        thread::scope(|scope| {
            let worker = scope.spawn(|| {
                encode(
                    &ffmpeg,
                    &destination,
                    [2, 2],
                    [30, 1],
                    &cancel,
                    move |mut input| {
                        let frame = vec![0; 8 * 1024 * 1024];
                        ready.send(()).unwrap();
                        input.write_all(&frame).map_err(|error| error.to_string())
                    },
                )
            });
            let started = rendering.recv_timeout(Duration::from_secs(5));
            let cancelled_at = Instant::now();
            // Use the same cancellation token as the background export job.
            cancel.cancel();
            started.unwrap();
            assert_eq!(worker.join().unwrap().unwrap_err(), "task cancelled");
            assert!(cancelled_at.elapsed() < Duration::from_secs(5));
        });
        assert_eq!(fs::read(destination).unwrap(), b"existing output");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    }
}
