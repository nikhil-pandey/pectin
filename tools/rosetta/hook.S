// emit_word jumps here. The Rust hook calls append for each replacement instruction.
    .section .text.entry, "ax"
    .globl  hook_entry
hook_entry:
    b       hook
append:
    .globl  append
    stp     x20, x19, [sp, #-32]!                   // the instruction that the jump replaced
    b       emit_word + 4
