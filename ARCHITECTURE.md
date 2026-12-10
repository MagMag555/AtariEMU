# Architecture

The crate is split into four layers:

- `cartridge`: image loading, validation and raw 2/4 KiB ROM reads.
- `cpu`: a standalone 6507 programming model driven through a small bus trait.
- `hardware`: Atari address space, RAM, TIA/RIOT register state, video timing counters and machine reset.
- `console` and the binary front end: commands and egui presentation, kept outside the CPU implementation.

The current machine deliberately returns an explicit CPU error for unknown opcodes. That keeps the visible PC and failure diagnosable while instruction coverage is developed. The present renderer and device maps are scaffolding and must not be used to claim compatibility or cycle accuracy.

Planned implementation order:

1. Finish all documented 6502 opcodes and add instruction/timing vectors.
2. Model 6507/TIA/RIOT bus decode and access timing at color-clock granularity.
3. Render TIA playfield, player, missile and ball pipelines with collisions.
4. Implement RIOT timer, ports and interrupt behavior.
5. Add cartridge mapper detection/banking, input and TIA sound output.
6. Extend the UI with debugger, trace, breakpoints, memory view and settings.
7. Run known public test ROMs and record compatibility results.
