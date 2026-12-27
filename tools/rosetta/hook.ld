/* Only the linked instructions are copied into the translator's __TEXT padding. */
ENTRY(hook_entry)
SECTIONS {
    .text hook_base : {
        KEEP(*(.text.entry))
        *(.text .text.*)
    }
    .unsupported : { *(.rodata* .data* .bss* COMMON .got* .dynamic* .rela*) }
    /DISCARD/ : { *(.comment* .note* .eh_frame* .ARM.attributes*) }
}
ASSERT(hook_entry == hook_base, "Rosetta hook entry misplaced")
ASSERT(!SIZEOF(.unsupported), "Rosetta hook requires data or relocations")
