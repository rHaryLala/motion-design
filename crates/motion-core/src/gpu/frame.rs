//! Une image en cours sur la carte : la suite de ses gestes, puis son retour en mémoire.

use super::{Block, Gpu, patience};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use tiny_skia::Pixmap;

/// Place des réglages de tous les gestes d'une image.
const NOTES: u64 = 1 << 20;
/// Gestes confiés d'un coup. Un pilote abandonne une carte qui garde trop longtemps le même paquet, ou un paquet trop gros.
const PACK: u32 = 256;

pub(crate) struct Frame {
    pub gpu: Arc<Gpu>,
    now: RefCell<Now>,
    /// Trop grande pour elle : le processeur fera celle-ci.
    lost: Cell<bool>,
}

struct Now {
    enc: Option<wgpu::CommandEncoder>,
    notes: Block,
    text: Vec<u8>,
    steps: u32,
    /// Le paquet d'avant : on ne prend jamais plus de deux paquets d'avance.
    last: Option<wgpu::SubmissionIndex>,
    /// Zones que la carte est seule à écrire : elles resservent dans la même image.
    spare: Vec<Block>,
    hold: Vec<Arc<Block>>,
}

pub(crate) enum P {
    U(u32),
    I(i32),
    F(f32),
}

impl Frame {
    pub fn new(gpu: &Arc<Gpu>) -> Option<Frame> {
        let notes = gpu.block(NOTES, false)?;
        let enc = Some(gpu.device.create_command_encoder(&Default::default()));
        Some(Frame { gpu: gpu.clone(), now: RefCell::new(Now { enc, notes, text: Vec::new(), steps: 0, last: None, spare: Vec::new(), hold: Vec::new() }), lost: Cell::new(false) })
    }

    /// Une zone vide.
    pub fn clean(&self, bytes: u64) -> Option<Block> {
        let b = self.raw(bytes)?;
        let mut n = self.now.borrow_mut();
        n.enc.as_mut()?.clear_buffer(b.get(), 0, Some(bytes.next_multiple_of(4)));
        Some(b)
    }

    /// Une zone dont tout le contenu va être remplacé.
    pub fn raw(&self, bytes: u64) -> Option<Block> {
        let mut n = self.now.borrow_mut();
        let fits = |b: &Block| b.get().size() >= bytes && b.get().size() <= bytes.max(4096) * 2;
        if let Some(i) = n.spare.iter().position(fits) {
            return Some(n.spare.swap_remove(i));
        }
        drop(n);
        self.gpu.block(bytes, false)
    }

    pub fn give(&self, b: Block) {
        self.now.borrow_mut().spare.push(b);
    }

    /// Envoie des octets. La zone ne ressert pas dans cette image : tout ce qu'on envoie arrive avant le premier geste.
    pub fn send(&self, data: &[u8]) -> Option<Arc<Block>> {
        let b = Arc::new(self.gpu.block(data.len() as u64, false)?);
        self.gpu.queue.write_buffer(b.get(), 0, data);
        self.keep(b.clone());
        Some(b)
    }

    pub fn keep(&self, b: Arc<Block>) {
        self.now.borrow_mut().hold.push(b);
    }

    /// Ajoute un geste, sur `size` cases (déjà comptées en groupes).
    pub fn step(&self, name: &str, set: &[P], dst: &Block, src: &Block, size: (u32, u32)) {
        let mut n = self.now.borrow_mut();
        let n = &mut *n;
        let from = n.text.len().next_multiple_of(self.gpu.align as usize);
        if n.steps >= PACK || (from + set.len() * 4) as u64 > NOTES {
            // Le paquet est plein : on fait déjà ce qui est noté.
            let at = self.submit(n, None);
            if let Some(old) = std::mem::replace(&mut n.last, at) {
                let done = self.gpu.device.poll(wgpu::PollType::Wait { submission_index: Some(old), timeout: Some(patience()) });
                if done.is_err() {
                    self.gpu.fail("Elle ne répond plus.".into());
                }
            }
        }
        n.steps += 1;
        self.note(n, name, set, dst, src, size)
    }

    fn note(&self, n: &mut Now, name: &str, set: &[P], dst: &Block, src: &Block, size: (u32, u32)) {
        let from = n.text.len().next_multiple_of(self.gpu.align as usize);
        n.text.resize(from, 0);
        for v in set {
            let v = match v {
                P::U(v) => *v,
                P::I(v) => *v as u32,
                P::F(v) => v.to_bits(),
            };
            n.text.extend_from_slice(&v.to_ne_bytes());
        }
        let long = n.text.len() - from;
        let whole = |b: &'_ Block| b.get().size();
        let part = |b, offset, size| wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: b, offset, size: std::num::NonZero::new(size) });
        let group = self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.gpu.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: part(n.notes.get(), from as u64, long as u64) },
                wgpu::BindGroupEntry { binding: 1, resource: part(dst.get(), 0, whole(dst)) },
                wgpu::BindGroupEntry { binding: 2, resource: part(src.get(), 0, whole(src)) },
            ],
        });
        let Some(enc) = &mut n.enc else { return };
        let mut pass = enc.begin_compute_pass(&Default::default());
        pass.set_pipeline(&self.gpu.steps[name]);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(size.0, size.1, 1);
    }

    pub fn lose(&self) {
        self.lost.set(true);
    }

    pub fn is_lost(&self) -> bool {
        self.lost.get() || self.gpu.is_dead()
    }

    /// Envoie ce qui est prévu, et repart d'une feuille blanche.
    fn submit(&self, n: &mut Now, copy: Option<(&Block, &Block, u64)>) -> Option<wgpu::SubmissionIndex> {
        n.text.resize(n.text.len().next_multiple_of(4), 0);
        if !n.text.is_empty() {
            self.gpu.queue.write_buffer(n.notes.get(), 0, &n.text);
            n.text.clear();
        }
        n.steps = 0;
        let mut enc = n.enc.replace(self.gpu.device.create_command_encoder(&Default::default()))?;
        if let Some((from, to, bytes)) = copy {
            enc.copy_buffer_to_buffer(from.get(), 0, to.get(), 0, bytes);
        }
        Some(self.gpu.queue.submit([enc.finish()]))
    }

    /// Fait tout ce qui était prévu et rapporte une surface.
    pub fn read(&self, from: &Block, w: u32, h: u32) -> Option<Pixmap> {
        let bytes = w as u64 * h as u64 * 4;
        let back = self.gpu.block(bytes, true)?;
        let mut n = self.now.borrow_mut();
        let at = self.submit(&mut n, Some((from, &back, bytes)))?;
        drop(n);
        let slice = back.get().slice(..bytes);
        let (say, said) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| _ = say.send(r.is_ok()));
        let done = self.gpu.device.poll(wgpu::PollType::Wait { submission_index: Some(at), timeout: Some(patience()) });
        // La réponse peut être passée par un autre fil, qui attendait sa propre image : elle arrive alors un peu après.
        let ok = done.is_ok() && said.recv_timeout(patience()).unwrap_or(false);
        if !ok || self.gpu.is_dead() {
            self.gpu.fail("Elle ne répond plus.".into());
            return None;
        }
        let mut pm = Pixmap::new(w, h)?;
        match slice.get_mapped_range() {
            Ok(v) => pm.data_mut().copy_from_slice(&v),
            Err(_) => {
                self.gpu.fail("Elle ne rend pas son image.".into());
                return None;
            }
        }
        back.get().unmap();
        Some(pm)
    }
}
