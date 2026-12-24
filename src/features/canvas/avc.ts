export interface AccessUnit {
  data: Uint8Array<ArrayBuffer>;
  key: boolean;
  codec: string;
}

export class AvcStream {
  private buffer = new Uint8Array(0);
  private codec = "";

  push(bytes: Uint8Array): AccessUnit[] {
    if (this.buffer.length + bytes.length > 4 * 1024 * 1024) throw new Error("Video frame too large");
    const data = new Uint8Array(this.buffer.length + bytes.length);
    data.set(this.buffer);
    data.set(bytes, this.buffer.length);
    const units: AccessUnit[] = [];
    let start = 0;
    let hasFrame = false;
    let key = false;
    for (let i = 2; i + 2 < data.length; i++) {
      if (data[i] !== 1 || data[i - 1] || data[i - 2]) continue;
      const offset = i >= 3 && data[i - 3] === 0 ? i - 3 : i - 2;
      const type = data[i + 1] & 31;
      const slice = type === 1 || type === 5;
      const firstSlice = slice && (data[i + 2] & 128) !== 0;
      if (hasFrame && (firstSlice || [6, 7, 8, 9].includes(type))) {
        if (!this.codec) throw new Error("Missing H.264 configuration");
        units.push({ data: data.slice(start, offset), key, codec: this.codec });
        start = offset;
        hasFrame = false;
        key = false;
      }
      if (type === 7 && i + 4 < data.length) {
        const profile = Array.from(data.subarray(i + 2, i + 5), (b) => b.toString(16).padStart(2, "0"));
        this.codec = "avc1." + profile.join("");
      }
      if (slice) hasFrame = true;
      if (type === 5) key = true;
    }
    this.buffer = start ? data.slice(start) : data;
    return units;
  }
}
