/* One image from address 0; `pack` takes it and the list of its addresses out of the ELF file. */
ENTRY(_start)
SECTIONS
{
  . = 0;
  .image : { KEEP(*(.start)) *(.text .text.*) . = ALIGN(4); *(.rodata .rodata.*) . = ALIGN(4); *(.data .data.*) . = ALIGN(4); }
  .bss (NOLOAD) : { *(.bss .bss.* COMMON) . = ALIGN(4); }
  /DISCARD/ : { *(.comment) *(.note*) *(.eh_frame*) *(.gnu*) *(.llvm*) }
}
