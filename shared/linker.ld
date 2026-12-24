ENTRY(_start)

PHDRS
{
    text   PT_LOAD FLAGS(5); /* PF_R | PF_X */
    rodata PT_LOAD FLAGS(4); /* PF_R */
    data   PT_LOAD FLAGS(6); /* PF_R | PF_W */
    note   PT_NOTE FLAGS(4); /* PF_R */
}

SECTIONS
{
    . = 0x0000008000400000;

    .text : ALIGN(0x1000) {
        KEEP(*(.text._start))
        *(.text .text.*)
    } :text

    . = ALIGN(0x1000);
    .rodata : ALIGN(0x1000) {
        *(.rodata .rodata.*)
    } :rodata

    .note.freemodos.abi : ALIGN(4) {
        KEEP(*(.note.freemodos.abi))
    } :rodata :note

    . = ALIGN(0x1000);
    .data : ALIGN(0x1000) {
        *(.data.rel.ro .data.rel.ro.*)
        *(.got .got.*)
        *(.data .data.*)
    } :data

    .bss (NOLOAD) : {
        *(.bss .bss.*)
        *(COMMON)
    } :data

    /DISCARD/ : {
        *(.eh_frame*)
        *(.note.gnu*)
        *(.note.ABI-tag)
        *(.note.package)
        *(.comment)
        *(.dynamic)
        *(.rela*)
        *(.rel*)
        *(.interp)
        *(.dynsym)
        *(.dynstr)
        *(.hash)
        *(.gnu.hash)
    }
}
