//! The graphics card: how busy it is, its memory and its temperature. Asked of Windows itself, the way
//! Task Manager does, so it is the same for every maker. Read only while something shows it.
use std::collections::HashMap;
use std::time::Instant;
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Dxgi::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Gpu {
    pub name: String,
    /// The busiest part of the card, 0–1.
    pub load: f32,
    /// Bytes of its own memory; for a card inside the processor, what it may borrow.
    pub used: u64,
    pub total: u64,
    /// Celsius. Not every driver tells.
    pub heat: Option<f32>,
}

struct Card {
    luid: LUID,
    name: String,
    total: u64,
    /// Without memory of its own.
    shares: bool,
}

#[derive(Default)]
pub struct Sampler {
    card: Option<Card>,
    /// How long each part of the card had been at work, in 100 ns.
    nodes: HashMap<u32, i64>,
    at: Option<Instant>,
}

impl Sampler {
    /// The card with the most memory of its own. None when there is no card, only Windows drawing by itself.
    pub fn read(&mut self) -> Option<Gpu> {
        // A driver that was updated or restarted gives the card another number.
        for _ in 0..2 {
            if self.card.is_none() {
                self.card = best();
                self.nodes.clear();
                self.at = None;
            }
            let luid = self.card.as_ref()?.luid;
            if let Some(info) = ask(luid, D3DKMT_QUERYSTATISTICS_ADAPTER, 0) {
                let info = unsafe { info.AdapterInformation };
                return Some(self.measure(luid, info.NodeCount.min(64), info.NbSegments.min(64)));
            }
            self.card = None;
        }
        None
    }
    fn measure(&mut self, luid: LUID, nodes: u32, segments: u32) -> Gpu {
        let now = Instant::now();
        let past = self.at.replace(now).map(|t| now.duration_since(t).as_nanos() as f64 / 100.0);
        let mut load = 0.0f32;
        for n in 0..nodes {
            let Some(r) = ask(luid, D3DKMT_QUERYSTATISTICS_NODE, n) else { continue };
            let ran = unsafe { r.NodeInformation.GlobalInformation.RunningTime };
            if let (Some(was), Some(past)) = (self.nodes.insert(n, ran), past.filter(|p| *p > 0.0)) {
                load = load.max(((ran - was).max(0) as f64 / past) as f32);
            }
        }
        let card = self.card.as_ref();
        let shares = card.is_some_and(|c| c.shares);
        let mut used = 0;
        for s in 0..segments {
            let Some(r) = ask(luid, D3DKMT_QUERYSTATISTICS_SEGMENT, s) else { continue };
            let s = unsafe { r.SegmentInformation };
            // An aperture is a window into the main memory.
            if (s.Aperture != 0) == shares {
                used += s.BytesResident;
            }
        }
        let total = card.map_or(0, |c| c.total);
        Gpu {
            name: card.map(|c| c.name.clone()).unwrap_or_default(),
            load: load.min(1.0),
            used: if total > 0 { used.min(total) } else { used },
            total,
            heat: heat(luid),
        }
    }
}

fn best() -> Option<Card> {
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut cards = vec![];
        for i in 0..16 {
            let Ok(a) = f.EnumAdapters1(i) else { break };
            let Ok(d) = a.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let end = d.Description.iter().position(|c| *c == 0).unwrap_or(d.Description.len());
            // Cards inside a processor get a small piece of memory at the start and borrow the rest.
            let shares = d.DedicatedVideoMemory < 1 << 30;
            cards.push(Card {
                luid: d.AdapterLuid,
                name: String::from_utf16_lossy(&d.Description[..end]).trim().to_string(),
                total: if shares { d.SharedSystemMemory } else { d.DedicatedVideoMemory } as u64,
                shares,
            });
        }
        // The first of equal ones: Windows puts the one with the main screen first.
        cards.into_iter().rev().max_by_key(|c| (!c.shares, c.total))
    }
}

fn ask(luid: LUID, what: D3DKMT_QUERYSTATISTICS_TYPE, id: u32) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
    let mut q = D3DKMT_QUERYSTATISTICS { Type: what, AdapterLuid: luid, ..Default::default() };
    // The number of a part and the number of a piece of memory lie in the same place.
    q.Anonymous.QueryNode = D3DKMT_QUERYSTATISTICS_QUERY_NODE { NodeId: id };
    // Windows writes the answer into the question.
    let ok = unsafe { D3DKMTQueryStatistics(&raw mut q) }.is_ok();
    ok.then_some(unsafe { std::ptr::read_volatile(&raw const q.QueryResult) })
}

fn heat(luid: LUID) -> Option<f32> {
    unsafe {
        let mut o = D3DKMT_OPENADAPTERFROMLUID { AdapterLuid: luid, ..Default::default() };
        D3DKMTOpenAdapterFromLuid(&mut o).is_ok().then_some(())?;
        let mut p = D3DKMT_ADAPTER_PERFDATA::default();
        let mut q = D3DKMT_QUERYADAPTERINFO {
            hAdapter: o.hAdapter,
            Type: KMTQAITYPE_ADAPTERPERFDATA,
            pPrivateDriverData: (&raw mut p).cast(),
            PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
        };
        let ok = D3DKMTQueryAdapterInfo(&mut q).is_ok();
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: o.hAdapter });
        // In tenths of a degree; 0 from a driver that does not know.
        (ok && (10..1500).contains(&p.Temperature)).then(|| p.Temperature as f32 / 10.0)
    }
}
