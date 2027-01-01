// A running fractional phase keeps 44.1 kHz and 48 kHz inputs in sync.
class AriaInput extends AudioWorkletProcessor {
  constructor() {
    super();
    this.phase = this.sum = this.count = this.index = this.peak = 0;
    this.frame = new Int16Array(640);
  }
  process(inputs) {
    const mono = inputs[0]?.[0];
    if (!mono) return true;
    for (const sample of mono) {
      this.sum += sample;
      this.count++;
      this.phase += 16000;
      if (this.phase < sampleRate) continue;
      this.phase -= sampleRate;
      const value = Math.min(1, Math.max(-1, this.sum / this.count));
      this.count = this.sum = 0;
      this.peak = Math.max(this.peak, Math.abs(value));
      this.frame[this.index++] = Math.round(value * 32767);
      if (this.index === this.frame.length) {
        const pcm = this.frame.buffer;
        this.port.postMessage({pcm, peak: this.peak}, [pcm]);
        this.frame = new Int16Array(640);
        this.index = this.peak = 0;
      }
    }
    // The output stays silent. Never monitor the microphone through the speaker.
    return true;
  }
}
registerProcessor('aria-input', AriaInput);
