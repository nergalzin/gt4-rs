# Roadmap

Scope: Gran Turismo 4 Spec II 1.10 (built on the Online Public Beta's disc). Race physics and the computer drivers are
out of scope for now.

1. **Disc layer** (done): ISO 9660, the volume's file index, packed files, the boot ELF as the program.
2. **Menu scripts** (reader done): `.adc` versions 5 and 7. Next: the interpreter and the program's built-in classes the
   scripts call.
3. **Menu layouts**: the text layouts (`.mproject`, `.mwidget`) and their packing, with the Beta's property names
   (`packable`, `pack_children`, `pack_type_*`, `inner_pad_*`).
4. **Pictures and text**: `gpb1`/`gpb2` packs, `RT03` text, fonts.
5. **Window and drawing**: SDL3 or wgpu, a 2D pipeline for the menus.
6. **Menu flow to the Arcade's course list, car list and grid.**
7. **Settings and saves**: PS2 memory card images in and out.
8. Later: 3D models of cars and courses, then a race.
