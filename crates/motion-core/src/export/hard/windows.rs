//! Media Foundation, livré avec Windows : NVIDIA, AMD et Intel y inscrivent leur encodeur.
//!
//! Il écrit un fichier de travail, d'où l'on reprend les images à la fin. Ses bibliothèques sont cherchées au moment
//! de s'en servir : certaines éditions de Windows ne les ont pas, et le logiciel doit s'ouvrir quand même.

use super::{Out, Shape, Tidy, Yuv, weave};
use crate::video::mp4;
use std::ffi::c_void;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{GUID, HRESULT, HSTRING, Interface, PCSTR, s, w};

const NONE: &str = "Pas d'encodeur matériel utilisable";

fn bad(e: windows::core::Error) -> String {
    format!("Media Foundation : {e}")
}

/// Les fonctions dont on a besoin.
#[derive(Clone, Copy)]
struct Api {
    startup: unsafe extern "system" fn(u32, u32) -> HRESULT,
    shutdown: unsafe extern "system" fn() -> HRESULT,
    attributes: unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT,
    media: unsafe extern "system" fn(*mut *mut c_void) -> HRESULT,
    sample: unsafe extern "system" fn(*mut *mut c_void) -> HRESULT,
    buffer: unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT,
    writer: unsafe extern "system" fn(*const u16, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}

impl Api {
    fn load() -> Option<Api> {
        // SAFETY: les signatures sont celles que Microsoft documente ; les bibliothèques restent chargées.
        unsafe {
            let plat = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let rw = LoadLibraryExW(w!("mfreadwrite.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            macro_rules! find {
                ($lib:expr, $name:expr) => {{
                    let name: PCSTR = $name;
                    std::mem::transmute(GetProcAddress($lib, name)?)
                }};
            }
            Some(Api {
                startup: find!(plat, s!("MFStartup")),
                shutdown: find!(plat, s!("MFShutdown")),
                attributes: find!(plat, s!("MFCreateAttributes")),
                media: find!(plat, s!("MFCreateMediaType")),
                sample: find!(plat, s!("MFCreateSample")),
                buffer: find!(plat, s!("MFCreateMemoryBuffer")),
                writer: find!(rw, s!("MFCreateSinkWriterFromURL")),
            })
        }
    }
}

/// Récupère l'objet qu'une fonction vient de créer.
fn made<T: Interface>(f: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<T, String> {
    let mut p = std::ptr::null_mut();
    f(&mut p).ok().map_err(bad)?;
    if p.is_null() {
        return Err(NONE.into());
    }
    // SAFETY: en cas de succès, la fonction nous a remis un objet de ce type.
    Ok(unsafe { T::from_raw(p) })
}

/// Media Foundation allumé, tant que cette valeur existe.
struct Power(Api, bool);

impl Power {
    fn new() -> Result<Power, String> {
        let api = Api::load().ok_or("Pas d'encodeur : Media Foundation est absent de ce Windows.")?;
        // SAFETY: chaque ouverture réussie est refermée une fois, sur le même fil d'exécution.
        unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let p = (api.startup)(MF_VERSION, MFSTARTUP_FULL).ok();
            if let Err(e) = p {
                if com {
                    CoUninitialize();
                }
                return Err(format!("Pas d'encodeur : {e}"));
            }
            Ok(Power(api, com))
        }
    }
}

impl Drop for Power {
    fn drop(&mut self) {
        // SAFETY: voir `new`.
        unsafe {
            let _ = (self.0.shutdown)();
            if self.1 {
                CoUninitialize();
            }
        }
    }
}

pub(super) struct Chip {
    // L'ordre compte : l'encodeur se ferme, puis Media Foundation, puis le fichier s'efface.
    writer: Option<IMFSinkWriter>,
    stream: u32,
    power: Power,
    file: Tidy,
    shape: Shape,
    n: u64,
}

fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

impl Chip {
    pub fn new(s: Shape, near: &Path) -> Result<Chip, String> {
        let power = Power::new()?;
        // Certains pilotes refusent les réglages fins : on recommence sans eux. Chaque essai a son fichier, dans le dossier
        // temporaire : sans puce, Windows peut le tenir un moment, et il ne doit pas rester à côté de la vidéo.
        static TURN: AtomicU32 = AtomicU32::new(0);
        let turn = || format!("puce{}.part", TURN.fetch_add(1, Ordering::Relaxed));
        let test = |fine: bool| {
            let file = Tidy(std::env::temp_dir().join(format!("hetsika-{}-{}", std::process::id(), turn())));
            open(&power.0, s, &file.0, fine).map(|_| ())
        };
        let fine = match test(true) {
            Ok(()) => true,
            Err(e) => test(false).map(|_| false).map_err(|f| format!("{e} ; {f}"))?,
        };
        let file = Tidy(near.with_extension(turn()));
        let (writer, stream) = open(&power.0, s, &file.0, fine)?;
        Ok(Chip { writer: Some(writer), stream, power, file, shape: s, n: 0 })
    }

    pub fn push(&mut self, f: &Yuv, _: Out) -> Result<(), String> {
        let api = self.power.0;
        let size = f.y.len() + f.u.len() * 2;
        // SAFETY: la zone verrouillée fait au moins `size` octets, et rien d'autre n'y touche avant son retour.
        unsafe {
            let buf: IMFMediaBuffer = made(|p| (api.buffer)(size as u32, p))?;
            let mut at = std::ptr::null_mut();
            buf.Lock(&mut at, None, None).map_err(bad)?;
            let all = std::slice::from_raw_parts_mut(at, size);
            all[..f.y.len()].copy_from_slice(&f.y);
            weave(f, &mut all[f.y.len()..]);
            buf.Unlock().map_err(bad)?;
            buf.SetCurrentLength(size as u32).map_err(bad)?;
            let sample: IMFSample = made(|p| (api.sample)(p))?;
            sample.AddBuffer(&buf).map_err(bad)?;
            // En dixièmes de microseconde, sans que l'arrondi s'accumule.
            let time = |n: u64| (n * 10_000_000 / self.shape.fps as u64) as i64;
            sample.SetSampleTime(time(self.n)).map_err(bad)?;
            sample.SetSampleDuration(time(self.n + 1) - time(self.n)).map_err(bad)?;
            self.writer.as_ref().ok_or(NONE)?.WriteSample(self.stream, &sample).map_err(bad)?;
        }
        self.n += 1;
        Ok(())
    }

    pub fn finish(mut self, out: Out) -> Result<(), String> {
        // SAFETY: appel sans paramètre sur un objet valide.
        unsafe { self.writer.as_ref().ok_or(NONE)?.Finalize() }.map_err(bad)?;
        // Le fichier n'est libre qu'une fois l'encodeur rendu.
        self.writer = None;
        let io = |e: std::io::Error| e.to_string();
        let mut f = File::open(&self.file.0).map_err(io)?;
        let len = f.metadata().map_err(io)?.len();
        let t = mp4::read(&mut f, len)?;
        if t.samples.windows(2).any(|s| s[0].pts >= s[1].pts) {
            return Err("images rangées dans un autre ordre".into());
        }
        let (sets, wide) = settings(&t.config).ok_or("réglages illisibles")?;
        let mut data = Vec::new();
        let mut bits = Vec::new();
        for s in &t.samples {
            data.resize(s.size as usize, 0);
            f.seek(SeekFrom::Start(s.at)).map_err(io)?;
            f.read_exact(&mut data).map_err(io)?;
            bits.clear();
            if s.key {
                bits.extend(&sets);
            }
            let mut rest = &data[..];
            while rest.len() > wide {
                let n = rest[..wide].iter().fold(0, |n, b| n << 8 | *b as usize);
                let nal = rest.get(wide..wide + n).ok_or("image abîmée")?;
                bits.extend([0, 0, 0, 1]);
                bits.extend(nal);
                rest = &rest[wide + n..];
            }
            out(&bits)?;
        }
        Ok(())
    }
}

/// Réglages du décodeur (`avcC`), au format « Annex B », et taille des longueurs qui précèdent chaque bloc.
fn settings(b: &[u8]) -> Option<(Vec<u8>, usize)> {
    let wide = (b.get(4)? & 3) as usize + 1;
    let mut out = Vec::new();
    let mut at = 5;
    for mask in [31, 255] {
        let n = b.get(at)? & mask;
        at += 1;
        for _ in 0..n {
            let long = u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]) as usize;
            out.extend([0, 0, 0, 1]);
            out.extend(b.get(at + 2..at + 2 + long)?);
            at += 2 + long;
        }
    }
    Some((out, wide))
}

fn open(api: &Api, s: Shape, path: &Path, fine: bool) -> Result<(IMFSinkWriter, u32), String> {
    let attributes = || made::<IMFAttributes>(|p| unsafe { (api.attributes)(p, 8) });
    // SAFETY: appels documentés sur des objets que l'on vient de créer.
    unsafe {
        let how = attributes()?;
        how.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1).map_err(bad)?;
        how.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4).map_err(bad)?;
        let url = HSTRING::from(path);
        let writer: IMFSinkWriter = made(|p| (api.writer)(url.as_ptr(), std::ptr::null_mut(), how.as_raw(), p))?;
        let kind = |sub: &GUID| -> windows::core::Result<IMFMediaType> {
            let t: IMFMediaType = made(|p| (api.media)(p)).map_err(|_| windows::core::Error::empty())?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, sub)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, pair(s.w, s.h))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, pair(s.fps, 1))?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
            t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
            t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
            t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
            Ok(t)
        };
        let to = kind(&MFVideoFormat_H264).map_err(bad)?;
        to.SetUINT32(&MF_MT_AVG_BITRATE, s.bps).map_err(bad)?;
        to.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32).map_err(bad)?;
        let stream = writer.AddStream(&to).map_err(bad)?;
        let from = kind(&MFVideoFormat_NV12).map_err(bad)?;
        from.SetUINT32(&MF_MT_DEFAULT_STRIDE, s.w).map_err(bad)?;
        let set = attributes()?;
        if fine {
            // Débit variable, une image complète toutes les deux secondes, aucune image en avance sur les autres.
            set.SetUINT32(&CODECAPI_AVEncCommonRateControlMode, 2).map_err(bad)?;
            set.SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, s.bps).map_err(bad)?;
            set.SetUINT32(&CODECAPI_AVEncMPVGOPSize, s.fps * 2).map_err(bad)?;
            set.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, 0).map_err(bad)?;
        }
        writer.SetInputMediaType(stream, &from, &set).map_err(|e| format!("Pas d'encodeur : {e}"))?;
        writer.BeginWriting().map_err(bad)?;
        if !cfg!(test) && !is_chip(&writer, stream) {
            return Err(NONE.into());
        }
        Ok((writer, stream))
    }
}

/// Vrai si l'encodeur choisi par Windows est celui d'une carte, et non le sien.
unsafe fn is_chip(writer: &IMFSinkWriter, stream: u32) -> bool {
    let Ok(ex) = writer.cast::<IMFSinkWriterEx>() else { return false };
    for i in 0..6 {
        let mut kind = GUID::zeroed();
        let mut t: Option<IMFTransform> = None;
        // SAFETY: les deux adresses restent valides pendant l'appel.
        if unsafe { ex.GetTransformForStream(stream, i, Some(&mut kind), &mut t) }.is_err() {
            return false;
        }
        let Some(t) = t.filter(|_| kind == MFT_CATEGORY_VIDEO_ENCODER) else { continue };
        // SAFETY: lecture d'attributs sur un objet valide.
        let Ok(a) = (unsafe { t.GetAttributes() }) else { return false };
        let has = |g: &GUID| unsafe { a.GetItem(g, None) }.is_ok();
        // Windows impose à ces encodeurs, et à eux seuls, de travailler sans faire attendre.
        return has(&MFT_ENUM_HARDWARE_URL_Attribute) || unsafe { a.GetUINT32(&MF_TRANSFORM_ASYNC) }.is_ok_and(|v| v != 0);
    }
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn decoder_settings_are_unfolded() {
        let b = [1, 100, 0, 51, 0xFF, 0xE1, 0, 2, 0x67, 9, 1, 0, 1, 0x68];
        assert_eq!(super::settings(&b), Some((vec![0, 0, 0, 1, 0x67, 9, 0, 0, 0, 1, 0x68], 4)));
        assert_eq!(super::settings(&b[..9]), None);
    }
}
