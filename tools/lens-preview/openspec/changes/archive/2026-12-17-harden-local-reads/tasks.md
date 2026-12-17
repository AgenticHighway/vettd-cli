# Tasks

- [x] 1. Unreadable files and folders are named. Verify: `unreadable_log_file_is_named_in_a_note` (skips itself when run as root); by hand as `nobody`, both notes print.
- [x] 2. Home folder never means the current folder. Verify: `no_home_folder_never_means_the_current_folder`.
- [x] 3. Failed stdout writes. Verify: `failed_stdout_write_is_an_error_but_a_closed_pipe_is_not` (Linux, `/dev/full`).
- [x] 4. Byte order mark. Verify: `byte_order_mark_keeps_the_first_line`.
- [x] 5. Base64 data. Verify: `base64_data_is_not_counted_as_text`.
- [x] 6. Saturating week sum. Verify: by reading; only damaged logs come near $42.9M in a week.
