import { Channel, invoke } from "@tauri-apps/api/core";
import { AvcStream } from "./avc";

export interface VideoStats {
  at: number;
  fps: number;
  drawn: number;
  dropped: number;
}

export function playVideo(
  canvas: HTMLCanvasElement,
  serial: string,
  transport: string,
  report: (result: VideoStats | string) => void,
) {
  const context = canvas.getContext("2d", { alpha: false });
  if (!context || typeof VideoDecoder === "undefined") {
    report("This WebView cannot decode live video.");
    return;
  }

  const channel = new Channel<ArrayBuffer>();
  const stream = new AvcStream();
  let closed = false;
  let codec = "";
  let last = Date.now();
  let sampleStart = last;
  let frames = 0;
  let sequence = 0;
  let pending = Promise.resolve();
  const feedback = (stop: boolean) => invoke("canvas_video_feedback", { id: channel.id, stop });

  let drawn = 0;
  let dropped = 0;
  let latest: VideoFrame | undefined;
  let repaint: number | undefined;
  let fallback: number | undefined;

  function cancelPaint() {
    if (repaint !== undefined) window.cancelAnimationFrame(repaint);
    window.clearTimeout(fallback);
    repaint = fallback = undefined;
  }

  const paint = () => {
    cancelPaint();
    const frame = latest;
    latest = undefined;
    if (!frame) return;
    try {
      if (canvas.width !== frame.displayWidth || canvas.height !== frame.displayHeight) {
        canvas.width = frame.displayWidth;
        canvas.height = frame.displayHeight;
      }
      context.drawImage(frame, 0, 0);
      last = Date.now();
      frames++;
      drawn++;
      if (drawn === 1) report({ at: last, fps: 0, drawn, dropped });
    } catch (error) {
      fail(error);
    } finally {
      frame.close();
    }
  };

  const decoder = new VideoDecoder({
    output(frame) {
      if (closed) return frame.close();
      if (latest) {
        latest.close();
        dropped++;
      }
      latest = frame;
      if (Date.now() - last >= 16) return paint();
      if (repaint === undefined) {
        repaint = window.requestAnimationFrame(paint);
        fallback = window.setTimeout(paint, 50);
      }
    },
    error: fail,
  });

  const timer = window.setInterval(() => {
    const now = Date.now();
    if (now - last >= 5000) {
      fail("No new video frames for 5 seconds.");
    } else if (drawn) {
      report({ at: last, drawn, dropped, fps: Math.round((1000 * frames) / Math.max(1, now - sampleStart)) });
    }
    frames = 0;
    sampleStart = now;
  }, 1000);

  function stop() {
    if (closed) return;
    closed = true;
    window.clearInterval(timer);
    cancelPaint();
    latest?.close();
    latest = undefined;
    canvas.width = canvas.height = 0;
    if (decoder.state !== "closed") decoder.close();
    void feedback(true).catch(() => {});
  }

  function fail(error: unknown) {
    if (closed) return;
    stop();
    report(String(error));
  }

  channel.onmessage = (bytes) => {
    pending = pending.then(async () => {
      if (closed) return;
      for (const unit of stream.push(new Uint8Array(bytes))) {
        if (codec !== unit.codec) {
          const config = { codec: unit.codec, optimizeForLatency: true };
          const { supported } = await VideoDecoder.isConfigSupported(config);
          if (closed) return;
          if (!supported || !unit.key) throw new Error("Unsupported video format");
          decoder.configure(config);
          codec = unit.codec;
        }
        if (decoder.decodeQueueSize >= 8) throw new Error("Video decoding is falling behind");
        decoder.decode(new EncodedVideoChunk({
          type: unit.key ? "key" : "delta",
          timestamp: ++sequence * 16667,
          data: unit.data,
        }));
      }
      await feedback(false);
    }).catch(fail);
  };
  void invoke("canvas_video", { serial, transport, output: channel }).catch(fail);
  return stop;
}
