# Bundled notification sound

`task-complete.wav` is the task-completion chime from
[claude-bell](https://github.com/ChALyX/claude-bell) v1.0.4 (`sounds/complete.wav`),
copied byte-for-byte from this machine's installed plugin cache.

- Author / copyright: chalyx, 2026
- License: MIT, reproduced in [`LICENSE-claude-bell.txt`](LICENSE-claude-bell.txt)
- Original SHA-256: `f561f8692b178d73cb6ad637b3d90b6c779f4a4da3eb3cdb493192e4e243194c`
- Format: mono, 16-bit PCM WAV, 44.1 kHz, about 1.1 s (97,064 bytes)

It is embedded in the executable and played asynchronously with the custom
success sound. The Windows shell balloon is requested with `NIIF_NOSOUND` so
there is no second stock Windows chime. The sound and system notice are used
only when the "打开任务执行成功的通知" preference is enabled. The user can
choose 35%, 50%, 75% (default) or 100% chime volume; lower levels attenuate
only the PCM samples in a private playback buffer, leaving the RIFF header
and duration unchanged.

Why this file: it is a short, gentle resolved two-note completion chime designed
specifically for "task finished" feedback, and its MIT license is explicit.
opencode's `opencode.default` pack lives embedded inside its own executable;
it was found while investigating options, but was not extracted or copied.