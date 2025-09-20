use anyhow::{Context, Result};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::mem::size_of;
use std::os::fd::AsRawFd;

// Known E810 PF register offsets (from ice hw headers)
// PFGEN_CTRL:        0x00091000
// PF_FW_ATQLEN:      0x00080200
// PF_FW_ARQLEN:      0x00080280
// PFINT_OICR:        0x0016CA00

const PFGEN_CTRL:   usize = 0x0009_1000;
const PF_FW_ATQLEN: usize = 0x0008_0200;
const PF_FW_ARQLEN: usize = 0x0008_0280;
const PFINT_OICR:   usize = 0x0016_CA00;

fn main() -> Result<()> {
    // Adjust if you switch ports:
    let bdf = "0000:17:00.0";
    let res0 = format!("/sys/bus/pci/devices/{}/resource0", bdf);
    let cfg  = format!("/sys/bus/pci/devices/{}/config",    bdf);

    // 0) Show vendor/device from PCI config (sanity)
    {
        let mut f = OpenOptions::new().read(true).open(&cfg)
            .with_context(|| format!("open {}", cfg))?;
        let mut buf = [0u8; 4];
        f.read_exact(&mut buf).context("read config")?;
        let vendor = u16::from_le_bytes([buf[0], buf[1]]);
        let device = u16::from_le_bytes([buf[2], buf[3]]);
        println!("[ok] PCI config: vendor=0x{:04x} device=0x{:04x}", vendor, device);
    }

    // 1) Map a larger slice of BAR0 so our offsets are in-range (2 MiB covers 0x0016CA00)
    let map_len: usize = 0x0020_0000; // 2 MiB
    let f = OpenOptions::new().read(true).write(true).open(&res0)
        .with_context(|| format!("open {}", res0))?;
    let fd = f.as_raw_fd();

    let ptr = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            map_len,
            libc::PROT_READ,   // keep read-only for safety while exploring
            libc::MAP_SHARED,
            fd,
            0,                 // BAR0 starts at offset 0 in resource0
        )
    };
    if ptr == libc::MAP_FAILED {
        return Err(std::io::Error::last_os_error()).context("mmap(resource0) failed");
    }
    println!("[ok] mmapped BAR0 @ {:p} ({} KiB)", ptr, map_len / 1024);

    // Tiny helper to read a 32-bit register at 'off'
    unsafe fn rd32(mmio: *const u8, off: usize) -> u32 {
        (mmio.add(off) as *const u32).read_volatile()
    }

    let base = ptr as *const u8;

    // 2) Read a few *real* registers
    unsafe {
        let atqlen = rd32(base, PF_FW_ATQLEN);
        let arqlen = rd32(base, PF_FW_ARQLEN);
        let pfctrl = rd32(base, PFGEN_CTRL);
        let oicr   = rd32(base, PFINT_OICR);

        println!("PF_FW_ATQLEN @0x{:06x} = 0x{:08x}", PF_FW_ATQLEN, atqlen);
        println!("PF_FW_ARQLEN @0x{:06x} = 0x{:08x}", PF_FW_ARQLEN, arqlen);
        println!("PFGEN_CTRL   @0x{:06x} = 0x{:08x}", PFGEN_CTRL,   pfctrl);
        println!("PFINT_OICR   @0x{:06x} = 0x{:08x}", PFINT_OICR,   oicr);
    }

    unsafe { libc::munmap(ptr, map_len); }
    println!("[done] BAR0 mapped; valid PF regs read.");
    std::io::stdout().flush().ok();
    Ok(())
}
