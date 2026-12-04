# Fixtures

These files come from the libarchive test suite
(https://github.com/libarchive/libarchive/tree/master/libarchive/test), uudecoded and renamed.
libarchive is distributed under the BSD 2-Clause license
(https://github.com/libarchive/libarchive/blob/master/COPYING).

| file | libarchive original |
| --- | --- |
| joliet.iso.Z | test_read_format_iso_joliet.iso.Z |
| joliet_rockridge.iso.Z | test_read_format_iso_joliet_rockridge.iso.Z |
| rockridge.iso.Z | test_read_format_iso_rockridge.iso.Z |
| multi_extent.iso.Z | test_read_format_iso_multi_extent.iso.Z |
| joliet_cycle.iso.Z | test_read_format_iso_joliet_utf16be_cycle.iso.Z |
| single.tar.lzo | test_read_filter_lzop.tar.lzo |
| multiple_parts.tar.lzo | test_read_filter_lzop_multiple_parts.tar.lzo |
| compat.tar.lzo | test_compat_lzop_1.tar.lzo |
| gzip.rpm | test_read_format_cpio_svr4_gzip_rpm.rpm |
| bzip2.rpm | test_read_format_cpio_svr4_bzip2_rpm.rpm |

DMG, ALZ, rzip and the xz/zstd RPM cases are built byte by byte inside the tests.
