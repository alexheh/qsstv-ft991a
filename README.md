# qsstv-ft991a

Helper scripts for running QSSTV with a Yaesu FT-991A over its USB codec (PipeWire/Pulse).

- `qsstv_sink.sh up|down|status` – creates virtual sinks `qsstv_rx` / `qsstv_tx` (TX is mono so audio reaches both channels) and loopbacks to the radio's USB codec.
- `qsstv_run.sh` – brings the sinks up, points QSSTV's CAT/PTT serial ports at the CP2105 by-id links, and launches QSSTV bound to the virtual sinks.
