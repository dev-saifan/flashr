use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::FileTypeExt;
use std::process::Command;
use std::time::Instant;

const BUFFER_SIZE: usize = 4 * 1024 * 1024;
const SECTOR_ALIGN: usize = 4096;

fn normalize_device_path(target: &str) -> String {
    if cfg!(target_os = "macos") && target.starts_with("/dev/disk") {
        let raw = target.replacen("/dev/disk", "/dev/rdisk", 1);
        if fs::metadata(&raw).is_ok() {
            println!("[macOS] Upgrading to raw device node for faster I/O: {raw}");
            return raw;
        }
    }
    target.to_string()
}

fn is_safe_target(target: &str) -> Result<(), String> {
    let blocked = [
        "/",
        "/dev/sda", "/dev/nvme0n1", "/dev/vda", "/dev/xvda", "/dev/hda",
        "/dev/disk0", "/dev/rdisk0",
        "/dev/ada0", "/dev/da0", "/dev/nda0", "/dev/nvd0",
        "/dev/wd0", "/dev/sd0", "/dev/ld0",
        "/dev/rwd0c", "/dev/rwd0d", "/dev/rsd0c", "/dev/rsd0d",
    ];

    if blocked.contains(&target) {
        return Err(format!("[BLOCKED] Refusing to overwrite primary system drive: {target}"));
    }

    if !target.starts_with("/dev/") {
        return Err("[BLOCKED] Target path must be inside /dev/".into());
    }

    let name = target.trim_start_matches("/dev/");
    let looks_like_partition =
        (name.starts_with("sd") && name.len() > 3) ||
        (name.starts_with("nvme") && name.contains('p')) ||
        (name.starts_with("disk") && name.contains('s')) ||
        (name.starts_with("rdisk") && name.contains('s')) ||
        (name.starts_with("da") && (name.contains('p') || name.contains('s')));

    if looks_like_partition {
        return Err(format!(
            "[BLOCKED] '{target}' looks like a partition, not a whole disk device."
        ));
    }

    let meta = fs::metadata(target)
        .map_err(|e| format!("Cannot inspect '{target}': {e} (did you run with sudo/doas?)"))?;
    let ft = meta.file_type();

    if !ft.is_block_device() && !ft.is_char_device() {
        return Err(format!("[BLOCKED] '{target}' is not a Unix block or character device."));
    }

    Ok(())
}

fn unmount_device(dev_path: &str) -> Result<(), String> {
    println!("Unmounting any active partitions on {dev_path}...");

    if cfg!(target_os = "macos") {
        let block_dev = dev_path.replacen("/dev/rdisk", "/dev/disk", 1);
        let status = Command::new("diskutil")
            .args(["unmountDisk", &block_dev])
            .status()
            .map_err(|e| format!("Failed to run diskutil: {e}"))?;

        if !status.success() {
            return Err(format!("diskutil unmountDisk failed for {block_dev}"));
        }
        return Ok(());
    }

    if cfg!(target_os = "linux") {
        let mounts = fs::read_to_string("/proc/mounts")
            .map_err(|e| format!("Failed to read /proc/mounts: {e}"))?;

        for line in mounts.lines() {
            if let Some(mounted_dev) = line.split_whitespace().next() {
                if mounted_dev == dev_path || mounted_dev.starts_with(dev_path) {
                    println!("  Unmounting {mounted_dev}...");
                    let status = Command::new("umount")
                        .arg(mounted_dev)
                        .status()
                        .map_err(|e| format!("Failed to run umount: {e}"))?;

                    if !status.success() {
                        return Err(format!("Failed to unmount {mounted_dev} (target is busy)"));
                    }
                }
            }
        }
        return Ok(());
    }

    let output = Command::new("mount")
        .output()
        .map_err(|e| format!("Failed to run mount: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let raw_stripped = dev_path
        .replacen("/dev/rda", "/dev/da", 1)
        .replacen("/dev/rsd", "/dev/sd", 1)
        .replacen("/dev/rwd", "/dev/wd", 1)
        .trim_end_matches(['c', 'd'])
        .to_string();

    for line in stdout.lines() {
        if let Some(mounted_dev) = line.split_whitespace().next() {
            if mounted_dev.starts_with(&raw_stripped) {
                println!("  Unmounting {mounted_dev}...");
                let status = Command::new("umount")
                    .arg(mounted_dev)
                    .status()
                    .map_err(|e| format!("Failed to run umount: {e}"))?;

                if !status.success() {
                    return Err(format!("Failed to unmount {mounted_dev}"));
                }
            }
        }
    }

    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    if args.len() != 3 {
        eprintln!("Usage: sudo {} <image.iso> <target_device>", args[0]);
        eprintln!("  Linux   : sudo {} linux.iso /dev/sdb", args[0]);
        eprintln!("  macOS   : sudo {} linux.iso /dev/rdisk2", args[0]);
        eprintln!("  FreeBSD : sudo {} linux.iso /dev/da0", args[0]);
        eprintln!("  OpenBSD : doas {} linux.iso /dev/rsd1c", args[0]);
        return Ok(());
    }

    let iso_path = &args[1];
    let dev_path = normalize_device_path(&args[2]);

    is_safe_target(&dev_path)?;

    let mut src = File::open(iso_path)?;
    let total_bytes = src.metadata()?.len();

    println!("Unix Raw Image Flasher");
    println!("  OS Target : {}", env::consts::OS);
    println!("  Image     : {} ({:.1} MB)", iso_path, total_bytes as f64 / (1024.0 * 1024.0));
    println!("  Device    : {}", dev_path);
    print!("Type YES to flash: ");
    io::stdout().flush()?;

    let mut confirm = String::new();
    io::stdin().read_line(&mut confirm)?;
    if confirm.trim() != "YES" {
        println!("Aborted.");
        return Ok(());
    }

    unmount_device(&dev_path)?;

    let mut dst = OpenOptions::new().write(true).open(&dev_path)?;
    let mut buffer = vec![0u8; BUFFER_SIZE];
    let mut written_total: u64 = 0;
    let start = Instant::now();

    loop {
        let mut bytes_read = 0;
        while bytes_read < BUFFER_SIZE {
            let n = src.read(&mut buffer[bytes_read..])?;
            if n == 0 {
                break;
            }
            bytes_read += n;
        }

        if bytes_read == 0 {
            break;
        }

        let mut write_len = bytes_read;
        let rem = write_len % SECTOR_ALIGN;
        if rem != 0 {
            let pad = SECTOR_ALIGN - rem;
            buffer[write_len..write_len + pad].fill(0);
            write_len += pad;
        }

        dst.write_all(&buffer[..write_len])?;
        written_total += bytes_read as u64;

        let elapsed = start.elapsed().as_secs_f64();
        let mb_written = written_total as f64 / (1024.0 * 1024.0);
        let speed = if elapsed > 0.01 { mb_written / elapsed } else { 0.0 };
        let percent = if total_bytes > 0 {
            (written_total as f64 / total_bytes as f64) * 100.0
        } else {
            100.0
        };

        print!("\r[{percent:5.1}%] {mb_written:7.1} MB  @  {speed:5.1} MB/s   ");
        io::stdout().flush()?;
    }

    println!("\nSyncing device buffers (fsync)...");
    dst.sync_all()?;
    println!("Finished cleanly! Safe to eject {dev_path}.");
    Ok(())
}

