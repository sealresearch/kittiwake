//! Light, real hardware detection used for "Recommended for your PC" badges.
//! Nothing here is slow: CPUID, one memory query, one DXGI adapter walk.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Other,
}

#[derive(Clone, Debug)]
pub struct Gpu {
    pub name: String,
    pub vendor: Vendor,
    pub vram_gb: f32,
}

#[derive(Clone, Debug)]
pub struct Specs {
    pub cpu: String,
    pub avx512_vnni: bool,
    pub avx512_bf16: bool,
    pub ram_gb: f32,
    pub gpus: Vec<Gpu>,
}

impl Specs {
    pub fn detect() -> Self {
        let (avx512_vnni, avx512_bf16) = avx512();
        Self {
            cpu: cpu_brand().unwrap_or_else(|| "Unknown CPU".into()),
            avx512_vnni,
            avx512_bf16,
            // Windows reports usable memory; round up to the installed size.
            ram_gb: ram_gb().map(|g| (g / 2.0).ceil() * 2.0).unwrap_or(0.0),
            gpus: gpus(),
        }
    }

    /// The strongest discrete GPU, if any.
    pub fn best_gpu(&self) -> Option<&Gpu> {
        self.gpus
            .iter()
            .max_by(|a, b| a.vram_gb.partial_cmp(&b.vram_gb).unwrap_or(std::cmp::Ordering::Equal))
    }

    pub fn nvidia(&self) -> Option<&Gpu> {
        self.gpus.iter().find(|g| g.vendor == Vendor::Nvidia)
    }

    /// Ocellus needs an NVIDIA RTX 30 series card or newer. Names it doesn't
    /// recognise get the benefit of the doubt.
    pub fn ocellus_ok(&self) -> bool {
        self.nvidia().is_some_and(|g| {
            let old = g.name.contains("GTX") || g.name.contains("GeForce MX");
            let series = g.name.split("RTX ").nth(1).and_then(|s| {
                s.chars().take_while(char::is_ascii_digit).collect::<String>().parse::<u32>().ok()
            });
            !old && series.is_none_or(|n| !(2000..3000).contains(&n))
        })
    }

    /// Cheep on the processor needs AVX-512 VNNI + BF16 (Zen 4+, Sapphire Rapids+).
    pub fn cheep_ok(&self) -> bool {
        self.avx512_vnni && self.avx512_bf16
    }

    pub fn short_cpu(&self) -> String {
        let s = self.cpu.replace("(R)", "").replace("(TM)", "").replace(" Processor", "");
        let s = s.split(" with ").next().unwrap_or(&s).to_string();
        s.split_whitespace()
            .filter(|w| !w.ends_with("-Core"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn short_gpu(&self) -> Option<String> {
        self.best_gpu().map(|g| {
            g.name
                .replace("NVIDIA ", "")
                .replace("GeForce ", "")
                .replace("AMD ", "")
                .replace("(R)", "")
                .trim()
                .to_string()
        })
    }
}

fn avx512() -> (bool, bool) {
    #[cfg(target_arch = "x86_64")]
    {
        (
            std::arch::is_x86_feature_detected!("avx512vnni"),
            std::arch::is_x86_feature_detected!("avx512bf16"),
        )
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        (false, false)
    }
}

fn cpu_brand() -> Option<String> {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;
        let max = __cpuid(0x8000_0000).eax;
        if max < 0x8000_0004 {
            return None;
        }
        let mut bytes = Vec::with_capacity(48);
        for leaf in 0x8000_0002u32..=0x8000_0004 {
            let r = __cpuid(leaf);
            for reg in [r.eax, r.ebx, r.ecx, r.edx] {
                bytes.extend_from_slice(&reg.to_le_bytes());
            }
        }
        let s = String::from_utf8_lossy(&bytes).trim_matches(char::from(0)).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        None
    }
}

#[cfg(target_os = "windows")]
fn ram_gb() -> Option<f32> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut m).ok()? };
    Some(m.ullTotalPhys as f32 / (1024.0 * 1024.0 * 1024.0))
}

#[cfg(not(target_os = "windows"))]
fn ram_gb() -> Option<f32> {
    None
}

#[cfg(target_os = "windows")]
fn gpus() -> Vec<Gpu> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
    let mut out: Vec<Gpu> = Vec::new();
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return out;
    };
    let mut i = 0;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(i) } {
        i += 1;
        let Ok(d) = (unsafe { adapter.GetDesc1() }) else { continue };
        if d.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        let len = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
        let name = String::from_utf16_lossy(&d.Description[..len]).trim().to_string();
        if name.contains("Microsoft Basic") || out.iter().any(|g| g.name == name) {
            continue;
        }
        let vendor = match d.VendorId {
            0x10DE => Vendor::Nvidia,
            0x1002 | 0x1022 => Vendor::Amd,
            0x8086 => Vendor::Intel,
            _ => Vendor::Other,
        };
        out.push(Gpu {
            name,
            vendor,
            vram_gb: d.DedicatedVideoMemory as f32 / (1024.0 * 1024.0 * 1024.0),
        });
    }
    out
}

#[cfg(not(target_os = "windows"))]
fn gpus() -> Vec<Gpu> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_cards_run_ocellus() {
        let ok = |name: &str, vendor| {
            let gpus = vec![Gpu { name: name.into(), vendor, vram_gb: 8. }];
            Specs { cpu: String::new(), avx512_vnni: false, avx512_bf16: false, ram_gb: 16., gpus }.ocellus_ok()
        };
        assert!(ok("NVIDIA GeForce RTX 5070", Vendor::Nvidia));
        assert!(ok("NVIDIA GeForce RTX 3050 Laptop GPU", Vendor::Nvidia));
        assert!(ok("NVIDIA RTX A2000", Vendor::Nvidia));
        assert!(!ok("NVIDIA GeForce RTX 2080 Ti", Vendor::Nvidia));
        assert!(!ok("NVIDIA GeForce GTX 1660", Vendor::Nvidia));
        assert!(!ok("AMD Radeon RX 9070 XT", Vendor::Amd));
    }
}
