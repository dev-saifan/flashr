# Flashr

A fast, zero-dependency `dd` replacement written in pure Rust for Linux, macOS, and BSD.

## Features
- **Fast Raw I/O:** Automatically upgrades `/dev/disk` to `/dev/rdisk` on macOS and uses 4 MB buffered chunks with 4096-byte sector alignment.
- **Built-in Safeguards:** Blocks primary system drives (`sda`, `nvme0n1`, `disk0`, `wd0`, `sd0`), rejects partitions, and requires `YES` confirmation before writing.
- **Auto-Unmount:** Unmounts active partitions automatically via `diskutil` (macOS) or `umount` (Linux/BSD) before flashing.
- **Live Progress:** Displays real-time percentage, megabytes written, and transfer speed (MB/s), followed by a clean `fsync`.

## Installation

### Linux & macOS
```sh
curl -fsSL https://flashr-sh.pages.dev/install.sh | sh
```

### FreeBSD (without curl)
```sh
fetch -o - https://flashr-sh.pages.dev/install.sh | sh
```

## Usage
```sh
sudo flashr <image.iso> <target_device>
```

### Examples
- **Linux:** `sudo flashr linux.iso /dev/sdb`
- **macOS:** `sudo flashr linux.iso /dev/rdisk2`
- **FreeBSD:** `sudo flashr linux.iso /dev/da0`
- **OpenBSD:** `doas flashr linux.iso /dev/rsd1c`
