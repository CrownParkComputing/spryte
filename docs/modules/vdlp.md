# VDLP

The display list engine in the memory-address driver/DMA controller reads
VLCBs and supplies current/previous video streams and control downloads to
the display path. US 5,502,462, cols. 8–9 and 14–18, describes this boundary;
WO 94/10644, pp. 66–67, describes the raster engine's S-bus/display connection.

## What the corpus says

Authority: [US 5,502,462](../../corpus/patents/pat5502462_-_display_list_management_mechanism_for_real-time_control_of_by-the-line_modifiable_video_display_system.pdf),
Detailed Description, cols. 14–20, Tables 1–4. The PDF is authoritative;
`corpus/text/` supplies its searchable extraction. The previous placeholder's
US 5,742,778 and Graphics Programming Guide are absent from this corpus.

## `vdlp.line_order`

`crates/core/src/vdlp.rs` provides an isolated `Vdlp` sequencer. Construct it
with a field's top VLCB byte address and initial current/previous addresses.
Call `line_order(read_word, modulo)` once per scan line. The reader supplies
logical 32-bit words at byte addresses; `modulo` supplies the byte address
step. Each result contains current/previous addresses, the active DMA control
word and optional download words to apply before that line. `video_dma_enabled`,
`incoming_lines` and `pixels_per_line` expose EnVDMA, VRes and Dmode.

Every VLCB loads its four mandatory preamble words, then exactly `ListLen`
optional words in memory order. CAValid and PAValid independently replace
the normally advanced current/previous address. The fourth word links the
next VLCB; lists need not be contiguous. Absolute links use that word directly.
Relative links add its byte displacement to the end of the four-word preamble,
as the patent's proofer does in cols. 119–120. Optional length does not move
that relative base.

For positive `NoLines`, this implementation emits the current line plus that
many additional lines before loading the linked VLCB. Table 1 explicitly
says additional lines, and col. 20 says 239 spans a 240-line screen. Col. 18's
count wording and appendix examples conflict with this reading; the choice
is recorded in the ledger and needs a hardware counter trace to settle.
Zero stops further VLCB transfers until the next field; video lines continue.

Call `begin_field(active_top)` at each field boundary. It preempts pending
links, loops and a zero-count hold, fetching the selected top on the next
line. The caller controls field length and odd/even top selection. The patent
mentions scan line 5 or 4 without assigning either to odd/even, so this routine
does not invent a beam schedule. Unreloaded video addresses survive fields;
no address reset is specified.

Table 1 names both NexPline operations without their bit polarity. This model
chooses zero to increment previous by modulo and one to copy the prior
current address. Current advances by modulo. The corpus does not supply
the modulo values, VRes/parity-dependent address algorithm or disabled-DMA
address evolution: the step is caller-supplied, VRes remains an input-format
flag, and address state advances even with EnVDMA clear. No pixel output is
invented for disabled DMA. Addresses wrap at 32 bits by deliberate host policy.
These choices need a VDLE programming specification or FZ-1 trace.

The routine rejects unaligned/unmapped list reads, reserved control bits,
reserved Dmodes and optional lengths above the prose limit of 50. Errors leave
sequencer state unchanged so the host can repair and retry. Hardware fault
responses, overflow decoding and malformed-list behaviour are unspecified;
these are host errors. All four words are read even when CAValid/PAValid are
clear. Zero optional length is supported.

Downloads and remaining DMA flags are passed through for downstream engines.
CLUT/display-path/translator effects (including Colors-Only), SlipStream,
pixel DMA, interpolation, bank mapping, bus timing, mid-line/page transfers
and core integration remain outside this routine. No hardware trace is claimed.

The ledger test `line_order::emits_lines_in_documented_order` checks linked
order, preamble/optional fetch order, positive counts, zero hold and address
validity against the cited passages. Focused companion tests cover full-screen
239/240 handling, field restart, loops, relative links, mode/DMA flags and
explicit host policies. Tests use synthetic words and no other core module.

Routines: [vdlp.line_order](../ledger/vdlp.md).
