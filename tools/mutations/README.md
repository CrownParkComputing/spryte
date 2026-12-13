<!-- SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0 -->

# Mutation checks

A test that passes proves nothing on its own: it has to fail when the
thing it guards is broken. Each script here breaks one behaviour on
purpose. `tools/mutate.sh` applies it, runs the named test, expects a
failure, and puts the file back.

```
tools/mutate.sh <file> <package> <test-filter> <mutation> <label>
tools/mutate.sh crates/core/src/dsp.rs retro3do-core \
    audlock_is_the_msb tools/mutations/m3.py "AUDLOCK is the MSB"
```

The harness checks the baseline first: the test must exist, run and pass
before anything is broken. That check is there because a filter matching
no tests exits zero, which the first version of this script read as "the
test survived the mutation" — it had simply run nothing at all. The same
slip deleted an uncommitted test, because the restore step is
`git checkout`: commit a test before you mutate the file it lives in.

| | Mutation | Test it must break |
|---|---|---|
| m1 | a page holding a window edge resolves by index instead of being walked | `the_page_index_answers_exactly_what_the_window_walk_answers` |
| m2 | the left/right edge no longer restarts the DSPP | `the_left_right_edge_restarts_a_sleeping_dspp_when_audlock_selects_it` |
| m3 | AUDLOCK set by any non-zero word, not the MSB | `audlock_is_the_msb_of_a_write_to_3eb` |
| m4 | the audio latches read as zero | `a_dspp_program_can_carry_a_word_to_the_audio_latch_and_out_as_a_sample` |
| m5 | an empty drawer fails the host again | `an_empty_drawer_is_answered_rather_than_failing_the_host` |
| m6 | damaged media reports one generic message | `damaged_media_says_which_kind_of_damage_it_is` |
| m7 | a plugged-in pad goes behind the keyboard | `a_plugged_in_controller_is_player_one_not_player_two` |
| m8 | the shelf always draws a card, never the scan | `the_shelf_spine_prefers_the_media_folder_scan_over_a_drawn_card` |
| m9 | the shelf ignores whether the drawer is open | `a_short_window_keeps_the_whole_view_for_the_machine` |
| m10 | the machine opens its own drawer on arrival | `the_console_comes_out_of_its_carton_shut_and_empty` |
| m11 | a scripted press lasts one frame | `headless_holds_each_press_then_returns_to_a_neutral_pad` |
| m12 | the debug window drops the stall ratio | `debug_window_reports_the_expansion_bus_stall_signature` |
| m13 | power off leaves the machine standing | `power_off_puts_the_machine_back_in_its_box` |
| m14 | the platter snaps to speed and to rest | `the_platter_winds_down_instead_of_stopping_dead` |
| m15 | shutting the drawer on a disc does not boot it | `shutting_the_drawer_on_a_disc_boots_that_disc` |
| m16 | a hidden title is keyed by position | `the_shelf_is_remembered_by_disc_stem_not_by_position` |
| m17 | a title put away stays on the shelf | `a_title_put_away_leaves_the_shelf_and_comes_back_on_show` |
| m18 | the shelf arrives without waiting | `the_shelf_arrives_only_once_the_machine_has_settled` |
| m19 | an unknown button in a press script is ignored | `press_script_rejects_what_it_cannot_honour` |
| m20 | spine textures are uploaded afresh every frame | `spine_textures_are_uploaded_once_per_title` |

All twenty are caught. m15 was not: the drawer being shut on a disc had
no test at all, only the empty drawer did. That test was written because
this check found the hole.

## The battery

`crates/front/src/battery.rs` is the host file that stands in for the
lithium cell behind the non-volatile store.

| | Mutation | Test it must break |
|---|---|---|
| b1 | an absent battery file is a host failure | `a_battery_file_that_is_not_there_is_a_store_that_was_never_written` |
| b2 | the file is read but never reaches the store | `the_battery_file_carries_every_byte_of_the_store_to_the_next_machine` |
| b3 | only the head of the store is written back | `the_battery_file_carries_every_byte_of_the_store_to_the_next_machine` |
| b4 | a write that cannot land is swallowed | `a_store_that_cannot_be_written_is_reported_rather_than_lost` |

All four are caught.
