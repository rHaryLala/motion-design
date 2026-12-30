//! La carte graphique : la trouver, la préparer, et lui confier des images.
//!
//! Elle n'est jamais indispensable. Dès qu'un geste échoue (pilote qui lâche, mémoire pleine, réponse trop lente),
//! on n'y touche plus et le processeur refait l'image : un export va toujours au bout, avec les mêmes couleurs.

pub(crate) mod frame;

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::Duration;

use crate::grade::Table;
use crate::model::Asset;

/// Ce qui calcule les images.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    /// La carte graphique si elle est plus rapide, sinon le processeur.
    #[default]
    Auto,
    /// Celle qui porte ce nom.
    Card(String),
    Cpu,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    /// Elle a sa propre mémoire. Sinon, elle fait partie du processeur.
    pub own: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Personne n'en a encore eu besoin.
    Asleep,
    Waking,
    On(Card),
    /// Le processeur calcule tout, parce qu'on l'a choisi.
    Off,
    /// Le processeur calcule tout, et voici pourquoi.
    Refused(String),
}

/// Au-delà, une carte qui ne répond pas ne répondra plus. Une carte simulée partage le processeur avec tous les
/// autres essais : sur une petite machine chargée, elle peut être très lente sans être en panne.
fn patience() -> Duration {
    Duration::from_secs(if simulated() { 600 } else { 20 })
}

/// Images préparées en même temps : assez pour ne jamais la laisser attendre, sans remplir sa mémoire.
const LANES: [usize; 2] = [3, 6];
/// Photos gardées dans sa mémoire, et zones en réserve.
const STORE: [u64; 2] = [384 << 20, 1 << 30];

pub(crate) const STEPS: [&str; 18] =
    ["fill", "grad", "over", "down", "kernel", "trail", "grow", "keep", "dye", "gleam", "gather", "share", "photo", "join", "cook", "sharpen", "speckle", "mark"];

struct Desk {
    choice: Choice,
    state: State,
    gpu: Option<Arc<Gpu>>,
}

static DESK: Mutex<Desk> = Mutex::new(Desk { choice: Choice::Cpu, state: State::Off, gpu: None });
/// 0 : processeur, 1 : à réveiller, 2 : prête.
static READY: AtomicU8 = AtomicU8::new(0);

thread_local! {
    /// Force ce fil d'exécution : le processeur, ou cette carte.
    static FORCED: std::cell::RefCell<Option<Option<Arc<Gpu>>>> = const { std::cell::RefCell::new(None) };
    static BUSY: Cell<u32> = const { Cell::new(0) };
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Choisit ce qui calcule les images. La carte ne se réveille qu'à la première image.
pub fn choose(c: Choice) {
    let mut d = lock(&DESK);
    if d.choice == c && !matches!(d.state, State::Refused(_)) {
        return;
    }
    d.gpu = None;
    d.state = if c == Choice::Cpu { State::Off } else { State::Asleep };
    READY.store(if c == Choice::Cpu { 0 } else { 1 }, Ordering::Release);
    d.choice = c;
}

pub fn choice() -> Choice {
    lock(&DESK).choice.clone()
}

pub fn state() -> State {
    let mut d = lock(&DESK);
    if d.gpu.as_ref().is_some_and(|g| g.dead.load(Ordering::Acquire)) {
        drop_card(&mut d);
    }
    d.state.clone()
}

fn drop_card(d: &mut Desk) {
    let why = d.gpu.take().map(|g| lock(&g.fault).clone()).unwrap_or_default();
    READY.store(0, Ordering::Release);
    d.state = State::Refused(why);
}

static WATCH: std::sync::OnceLock<fn(bool)> = std::sync::OnceLock::new();

/// Appelle `f` avant puis après chaque moment où un pilote pourrait emporter tout le logiciel.
pub fn on_wake(f: fn(bool)) {
    _ = WATCH.set(f);
}

pub(crate) fn watched<T>(f: impl FnOnce() -> T) -> T {
    static INSIDE: Mutex<u32> = Mutex::new(0);
    let step = |up: bool| {
        let mut n = lock(&INSIDE);
        *n = if up { *n + 1 } else { *n - 1 };
        if *n == up as u32 {
            WATCH.get().iter().for_each(|w| w(up));
        }
    };
    step(true);
    let v = f();
    step(false);
    v
}

/// Réveille la carte choisie et vérifie qu'elle dessine juste. Peut prendre une seconde.
pub fn wake() {
    let choice = {
        let mut d = lock(&DESK);
        if d.state != State::Asleep {
            return;
        }
        d.state = State::Waking;
        d.choice.clone()
    };
    let got = watched(|| guarded(|| open(&choice)));
    let mut d = lock(&DESK);
    // Un autre choix a pu être fait entre-temps.
    if d.state != State::Waking || d.choice != choice {
        return;
    }
    match got {
        Ok(g) => {
            d.state = State::On(g.card.clone());
            d.gpu = Some(g);
            READY.store(2, Ordering::Release);
        }
        Err(e) => {
            d.state = State::Refused(e);
            READY.store(0, Ordering::Release);
        }
    }
}

/// La carte qui sert à ce fil d'exécution, si elle est prête.
pub(crate) fn current() -> Option<Arc<Gpu>> {
    if let Some(f) = FORCED.with_borrow(|f| f.clone()) {
        return f.filter(|g| !g.dead.load(Ordering::Acquire));
    }
    match READY.load(Ordering::Acquire) {
        0 => return None,
        1 => {
            // L'image en cours n'attend pas : le processeur s'en charge.
            static ONCE: AtomicBool = AtomicBool::new(false);
            if !ONCE.swap(true, Ordering::AcqRel) {
                std::thread::spawn(|| {
                    wake();
                    ONCE.store(false, Ordering::Release);
                });
            }
            return None;
        }
        _ => {}
    }
    let mut d = lock(&DESK);
    if d.gpu.as_ref()?.dead.load(Ordering::Acquire) {
        drop_card(&mut d);
    }
    d.gpu.clone()
}

/// Vrai si la carte a le droit de servir à ce fil d'exécution.
pub(crate) fn allowed() -> bool {
    FORCED.with_borrow(|f| f.as_ref().map(|g| g.is_some())).unwrap_or_else(|| READY.load(Ordering::Acquire) != 0)
}

/// Ce que ce fil d'exécution impose, à transmettre à ceux qu'il lance.
pub(crate) fn forced() -> Option<Option<Arc<Gpu>>> {
    FORCED.with_borrow(|f| f.clone())
}

pub(crate) fn passing<T>(f: Option<Option<Arc<Gpu>>>, work: impl FnOnce() -> T) -> T {
    match f {
        Some(g) => with(g, work),
        None => work(),
    }
}

/// Fait un travail avec cette carte, ou avec le seul processeur.
pub(crate) fn with<T>(g: Option<Arc<Gpu>>, f: impl FnOnce() -> T) -> T {
    struct Back(Option<Option<Arc<Gpu>>>);
    impl Drop for Back {
        fn drop(&mut self) {
            FORCED.set(self.0.take());
        }
    }
    let _back = Back(FORCED.replace(Some(g)));
    f()
}

/// Une bibliothèque de pilote peut s'arrêter net : cela ne doit pas fermer le logiciel.
fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err("Son pilote s'est arrêté.".into()))
}

/// Attend une réponse qui est, ici, toujours déjà prête.
fn now<T>(f: impl Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Les essais tournent sur une carte simulée.
fn simulated() -> bool {
    cfg!(test) || std::env::var_os("HETSIKA_CARTE_SIMULEE").is_some()
}

fn adapters() -> Vec<(Card, wgpu::Adapter)> {
    static LIST: Mutex<Option<Vec<(Card, wgpu::Adapter)>>> = Mutex::new(None);
    let mut list = lock(&LIST);
    if let Some(l) = &*list {
        return l.clone();
    }
    let mut out: Vec<(Card, wgpu::Adapter)> = Vec::new();
    let backs = [wgpu::Backends::VULKAN, wgpu::Backends::METAL, wgpu::Backends::DX12];
    for back in backs.into_iter().filter(|b| wgpu::Instance::enabled_backend_features().contains(*b)) {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        (desc.flags, desc.backends) = (wgpu::InstanceFlags::empty(), back);
        let found = guarded(|| Ok(now(wgpu::Instance::new(desc).enumerate_adapters(back)))).unwrap_or_default();
        for a in found {
            let i = a.get_info();
            let real = matches!(i.device_type, wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu);
            let l = a.limits();
            let able = l.max_storage_buffer_binding_size >= 128 << 20 && l.max_buffer_size >= 256 << 20;
            // La même carte se présente une fois par façon de lui parler.
            if able && (real || simulated()) && !out.iter().any(|(c, _)| c.name == i.name) {
                out.push((Card { name: i.name, own: i.device_type == wgpu::DeviceType::DiscreteGpu }, a));
            }
        }
    }
    out.sort_by_key(|(c, _)| !c.own);
    *list = Some(out.clone());
    out
}

/// Les cartes de cet ordinateur, la plus puissante d'abord.
pub fn cards() -> Vec<Card> {
    adapters().into_iter().map(|a| a.0).collect()
}

fn open(c: &Choice) -> Result<Arc<Gpu>, String> {
    let all = adapters();
    let auto = !matches!(c, Choice::Card(_));
    let pick = match c {
        Choice::Card(name) => all.iter().find(|a| a.0.name == *name),
        _ => all.first(),
    };
    let (card, adapter) = pick.ok_or("Aucune carte graphique utilisable n'a été trouvée.")?;
    let g = Gpu::new(card.clone(), adapter)?;
    let (own, cpu) = crate::render::trial(&g)?;
    // Une carte logée dans le processeur partage sa mémoire et sa chaleur : elle doit gagner nettement.
    let gain = if g.card.own { 1 } else { 2 };
    if auto && !simulated() && own * gain > cpu {
        return Err("Sur cet ordinateur, le processeur est plus rapide.".into());
    }
    Ok(g)
}

/// La carte qui porte ce nom, prête, sans rien changer au choix en cours.
pub(crate) fn named(name: &str) -> Result<Arc<Gpu>, String> {
    if let Some(g) = lock(&DESK).gpu.clone().filter(|g| g.card.name == name && !g.is_dead()) {
        return Ok(g);
    }
    watched(|| {
        guarded(|| {
            let all = adapters();
            let (card, adapter) = all.iter().find(|a| a.0.name == name).ok_or("Cette carte graphique n'est plus là.")?;
            Gpu::new(card.clone(), adapter)
        })
    })
}

// ---------------------------------------------------------------- appareil

pub(crate) struct Gpu {
    pub card: Card,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub layout: wgpu::BindGroupLayout,
    pub steps: HashMap<&'static str, wgpu::ComputePipeline>,
    /// Plus grande zone de mémoire qu'elle accepte.
    pub most: u64,
    pub align: u64,
    dead: AtomicBool,
    fault: Mutex<String>,
    spare: Mutex<Vec<(wgpu::Buffer, bool)>>,
    store: Mutex<Store>,
    lanes: (Mutex<usize>, Condvar),
}

#[derive(Default)]
struct Store {
    all: HashMap<(usize, u32), (Weak<Asset>, Arc<Block>, u64)>,
    tick: u64,
    /// Tables d'étalonnage, les plus récentes à la fin.
    tables: Vec<(Vec<Arc<Table>>, Arc<Block>)>,
}

/// Une zone de sa mémoire, rendue à la réserve quand plus personne ne s'en sert.
pub(crate) struct Block {
    pub buffer: Option<wgpu::Buffer>,
    gpu: Weak<Gpu>,
    read: bool,
}

impl Block {
    pub fn get(&self) -> &wgpu::Buffer {
        self.buffer.as_ref().unwrap()
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        if let (Some(g), Some(b)) = (self.gpu.upgrade(), self.buffer.take()) {
            let mut s = lock(&g.spare);
            s.push((b, self.read));
            // Les plus anciennes d'abord : elles n'ont plus la bonne taille.
            while s.len() > 96 || s.iter().map(|b| b.0.size()).sum::<u64>() > g.store_size() {
                s.remove(0);
            }
        }
    }
}

/// Tailles arrondies, pour qu'une zone resserve à l'image suivante.
fn rounded(bytes: u64) -> u64 {
    let step = (bytes.next_power_of_two() / 8).max(4096);
    bytes.next_multiple_of(step)
}

impl Gpu {
    fn new(card: Card, adapter: &wgpu::Adapter) -> Result<Arc<Gpu>, String> {
        let have = adapter.limits();
        let most = (have.max_storage_buffer_binding_size as u64).min(have.max_buffer_size).min(1 << 30) & !255;
        let mut want = wgpu::Limits::downlevel_defaults();
        want.max_storage_buffer_binding_size = most as _;
        want.max_buffer_size = have.max_buffer_size;
        let desc = wgpu::DeviceDescriptor { label: None, required_limits: want, ..Default::default() };
        let (device, queue) = now(adapter.request_device(&desc)).map_err(|e| format!("Elle refuse de démarrer : {e}"))?;
        let entry = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[entry(0, true), entry(1, false), entry(2, true)],
        });
        let shape = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], ..Default::default() });
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(include_str!("draw.wgsl").into()),
        });
        let steps = STEPS
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(|name| {
                let pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(name),
                    layout: Some(&shape),
                    module: &module,
                    entry_point: Some(name),
                    compilation_options: Default::default(),
                    cache: None,
                });
                (name, pipe)
            })
            .collect();
        if let Some(e) = now(scope.pop()) {
            return Err(format!("Son pilote ne comprend pas le dessin : {e}"));
        }
        let align = device.limits().min_storage_buffer_offset_alignment.max(4) as u64;
        let lanes = LANES[card.own as usize];
        let g = Arc::new(Gpu {
            card,
            device,
            queue,
            layout,
            steps,
            most,
            align,
            dead: AtomicBool::new(false),
            fault: Mutex::default(),
            spare: Mutex::default(),
            store: Mutex::default(),
            lanes: (Mutex::new(lanes), Condvar::new()),
        });
        let w = Arc::downgrade(&g);
        g.device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            if let Some(g) = w.upgrade() {
                let why = if matches!(e, wgpu::Error::OutOfMemory { .. }) { "Sa mémoire est pleine.".to_string() } else { format!("Elle a refusé un calcul : {e}") };
                g.fail(why);
            }
        }));
        let w = Arc::downgrade(&g);
        g.device.set_device_lost_callback(move |_, why| {
            if let Some(g) = w.upgrade() {
                g.fail(format!("Elle ne répond plus. {why}"));
            }
        });
        Ok(g)
    }

    pub fn fail(&self, why: String) {
        let mut f = lock(&self.fault);
        if f.is_empty() {
            *f = why;
        }
        self.dead.store(true, Ordering::Release);
    }

    pub fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Acquire)
    }

    fn store_size(&self) -> u64 {
        STORE[self.card.own as usize]
    }

    pub(crate) fn why(&self) -> String {
        lock(&self.fault).clone()
    }

    /// Une zone libre d'au moins `bytes`. Rien : elle n'en accepte pas d'aussi grande.
    pub fn block(self: &Arc<Self>, bytes: u64, read: bool) -> Option<Block> {
        let size = rounded(bytes.max(4));
        if size > self.most {
            return None;
        }
        let hit = {
            let mut s = lock(&self.spare);
            s.iter().rposition(|b| b.1 == read && b.0.size() == size).map(|i| s.remove(i).0)
        };
        let buffer = hit.unwrap_or_else(|| {
            use wgpu::BufferUsages as U;
            let usage = if read { U::MAP_READ | U::COPY_DST } else { U::STORAGE | U::COPY_DST | U::COPY_SRC };
            self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false })
        });
        Some(Block { buffer: Some(buffer), gpu: Arc::downgrade(self), read })
    }

    /// Une taille d'une photo, dans sa mémoire. Elle y reste tant qu'il y a de la place.
    pub fn picture(self: &Arc<Self>, a: &Arc<Asset>, level: &tiny_skia::Pixmap) -> Option<Arc<Block>> {
        let key = (Arc::as_ptr(a) as usize, level.width());
        {
            let mut s = lock(&self.store);
            s.tick += 1;
            let tick = s.tick;
            if let Some(e) = s.all.get_mut(&key).filter(|e| e.0.strong_count() > 0) {
                e.2 = tick;
                return Some(e.1.clone());
            }
            // Une image de vidéo ne sert qu'une fois : sa place est tout de suite reprise.
            s.all.retain(|_, e| e.0.strong_count() > 0);
        }
        let b = Arc::new(self.block(level.data().len() as u64, false)?);
        self.queue.write_buffer(b.get(), 0, level.data());
        let mut s = lock(&self.store);
        let tick = s.tick;
        s.all.insert(key, (Arc::downgrade(a), b.clone(), tick));
        while s.all.len() > 1 && s.all.values().map(|e| e.1.get().size()).sum::<u64>() > self.store_size() {
            let old = s.all.iter().min_by_key(|e| e.1.2).map(|e| *e.0).unwrap();
            s.all.remove(&old);
        }
        Some(b)
    }

    /// Des tables d'étalonnage à la suite, et où commence chacune.
    pub fn tables(self: &Arc<Self>, all: &[Arc<Table>]) -> Option<(Arc<Block>, Vec<u32>)> {
        let mut once: Vec<Arc<Table>> = Vec::new();
        let mut spots = Vec::new();
        for t in all {
            let i = once.iter().position(|o| Arc::ptr_eq(o, t)).unwrap_or_else(|| {
                once.push(t.clone());
                once.len() - 1
            });
            spots.push((i * t.data.len()) as u32);
        }
        let same = |a: &[Arc<Table>]| a.len() == once.len() && a.iter().zip(&once).all(|(a, b)| Arc::ptr_eq(a, b));
        if let Some(e) = lock(&self.store).tables.iter().find(|e| same(&e.0)) {
            return Some((e.1.clone(), spots));
        }
        let bytes: Vec<u8> = once.iter().flat_map(|t| &t.data).flatten().flat_map(|v| v.to_ne_bytes()).collect();
        let b = Arc::new(self.block(bytes.len() as u64, false)?);
        self.queue.write_buffer(b.get(), 0, &bytes);
        let kept = &mut lock(&self.store).tables;
        if kept.len() >= 6 {
            kept.remove(0);
        }
        kept.push((once, b.clone()));
        Some((b, spots))
    }

    /// Attend son tour. Une image commencée peut en demander d'autres sans attendre.
    pub fn lane(self: &Arc<Self>) -> Lane {
        let inner = BUSY.get() > 0;
        BUSY.set(BUSY.get() + 1);
        if !inner {
            let mut free = lock(&self.lanes.0);
            while *free == 0 {
                free = self.lanes.1.wait(free).unwrap_or_else(|e| e.into_inner());
            }
            *free -= 1;
        }
        Lane(self.clone(), !inner)
    }
}

pub(crate) struct Lane(Arc<Gpu>, bool);

impl Drop for Lane {
    fn drop(&mut self) {
        BUSY.set(BUSY.get() - 1);
        if self.1 {
            *lock(&self.0.lanes.0) += 1;
            self.0.lanes.1.notify_one();
        }
    }
}

/// Ce qui n'a pas marché, s'il y a eu quelque chose.
pub(crate) fn verdict(g: &Gpu) -> Result<(), String> {
    if g.is_dead() { Err(g.why()) } else { Ok(()) }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::Aspect;
    use crate::render::{Options, render};

    /// Une carte simulée, si cet ordinateur en a une.
    pub(crate) fn any() -> Option<Arc<Gpu>> {
        static ONE: std::sync::OnceLock<Option<Arc<Gpu>>> = std::sync::OnceLock::new();
        ONE.get_or_init(|| {
            let (card, adapter) = adapters().into_iter().next()?;
            Some(Gpu::new(card, &adapter).unwrap())
        })
        .clone()
    }

    /// Plus grand écart, et part des valeurs qui s'écartent de plus de deux.
    fn gap(a: &[u8], b: &[u8]) -> (u8, f64) {
        let far = a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 2).count();
        (a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0), far as f64 / a.len() as f64)
    }

    #[test]
    fn every_template_looks_the_same_both_ways() {
        let Some(g) = any() else { return };
        let mut bad = Vec::new();
        for (i, t) in crate::templates::ALL.iter().enumerate() {
            let mut p = (t.build)(Aspect::ALL[i % Aspect::ALL.len()].0);
            p.unroll();
            let o = Options::fit(&p, 720);
            for u in [0.12, 0.5, 0.83] {
                let at = p.duration() * u;
                let a = with(Some(g.clone()), || render(&p, at, &o));
                verdict(&g).unwrap();
                let b = with(None, || render(&p, at, &o));
                let (most, far) = gap(a.data(), b.data());
                if far > 0.001 {
                    bad.push(format!("{} à {u} : écart {most}, {:.3} %", t.name, far * 100.0));
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn a_card_that_fails_leaves_the_image_to_the_processor() {
        let Some(g) = any() else { return };
        let broken = Gpu::new(g.card.clone(), &adapters()[0].1).unwrap();
        let mut p = (crate::templates::ALL[0].build)(Aspect::Wide);
        p.unroll();
        let o = Options::fit(&p, 720);
        let good = with(None, || render(&p, 1.0, &o));
        broken.fail("Panne simulée.".into());
        assert_eq!(with(Some(broken.clone()), || render(&p, 1.0, &o)).data(), good.data());
        assert_eq!(verdict(&broken), Err("Panne simulée.".to_string()));
    }

    #[test]
    fn a_name_that_is_gone_is_refused() {
        assert!(open(&Choice::Card("Carte retirée".into())).is_err());
    }
}
