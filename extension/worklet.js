// Mixes to mono and hands over 2048 samples (about 43 ms) at a time. A tab that plays nothing gives no input at all: it
// counts as silence, so that time goes on and the last sentence is finished.
registerProcessor("send", class extends AudioWorkletProcessor {
  buffer = new Float32Array(2048);
  filled = 0;
  process([input]) {
    for (let i = 0; i < (input[0]?.length ?? 128); i++) {
      let sum = 0;
      for (const channel of input) sum += channel[i];
      this.buffer[this.filled++] = sum / (input.length || 1);
      if (this.filled === this.buffer.length) {
        this.port.postMessage(this.buffer.buffer, [this.buffer.buffer]);
        this.buffer = new Float32Array(2048);
        this.filled = 0;
      }
    }
    return true;
  }
});
