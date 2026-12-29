//! VideoToolbox, livré avec macOS : la puce vidéo des Mac.

use super::{Out, Shape, Yuv, weave};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{CMSampleBuffer, CMTime, CMVideoFormatDescriptionGetH264ParameterSetAtIndex, kCMTimeInvalid, kCMVideoCodecType_H264};
use objc2_core_video::*;
use objc2_video_toolbox::*;
use std::ffi::c_void;
use std::path::Path;
use std::ptr::{NonNull, null_mut};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

/// Images confiées à la puce sans attendre leur retour.
const AHEAD: usize = 6;
const PATIENCE: Duration = Duration::from_secs(20);
/// Au-delà, l'encodeur attend sans doute d'autres images avant de rendre la première : celui des Mac Intel le fait.
const SOON: Duration = Duration::from_secs(2);

type Packet = Result<Vec<u8>, String>;

pub(super) struct Chip {
    session: CFRetained<VTCompressionSession>,
    // Doit survivre à la session, qui en garde l'adresse.
    _to: Box<Sender<Packet>>,
    from: Receiver<Packet>,
    shape: Shape,
    n: i64,
    waiting: usize,
    /// Cet encodeur garde des images d'avance : il ne les rend que si on les réclame.
    holds: bool,
}

fn ok(code: i32, what: &str) -> Result<(), String> {
    if code == 0 { Ok(()) } else { Err(format!("{what} ({code})")) }
}

impl Chip {
    pub fn new(s: Shape, _: &Path) -> Result<Chip, String> {
        let (to, from) = channel();
        let to: Box<Sender<Packet>> = Box::new(to);
        // SAFETY: les clés et les valeurs sont du type que documente Apple ; `to` reste en place jusqu'à la fin de la
        // session, refermée dans `drop`.
        unsafe {
            let must = CFDictionary::<CFString, CFType>::from_slices(
                &[kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder],
                &[CFBoolean::new(!cfg!(test)).as_ref()],
            );
            let mut out = null_mut();
            let code = VTCompressionSession::create(
                None,
                s.w as i32,
                s.h as i32,
                kCMVideoCodecType_H264,
                Some(must.as_opaque()),
                None,
                None,
                Some(done),
                &*to as *const Sender<Packet> as *mut c_void,
                NonNull::from(&mut out),
            );
            ok(code, "Pas d'encodeur matériel")?;
            let session = CFRetained::from_raw(NonNull::new(out).ok_or("Pas d'encodeur matériel")?);
            let chip = Chip { session, _to: to, from, shape: s, n: 0, waiting: 0, holds: false };
            let set = |key: &CFString, v: &CFType| ok(VTSessionSetProperty(&chip.session, key, Some(v)), "réglage refusé");
            set(kVTCompressionPropertyKey_AllowFrameReordering, CFBoolean::new(false).as_ref())?;
            set(kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_H264_High_AutoLevel.as_ref())?;
            set(kVTCompressionPropertyKey_AverageBitRate, CFNumber::new_i64(s.bps as i64).as_ref())?;
            set(kVTCompressionPropertyKey_MaxKeyFrameInterval, CFNumber::new_i64(s.fps as i64 * 2).as_ref())?;
            set(kVTCompressionPropertyKey_ColorPrimaries, kCVImageBufferColorPrimaries_ITU_R_709_2.as_ref())?;
            set(kVTCompressionPropertyKey_TransferFunction, kCVImageBufferTransferFunction_ITU_R_709_2.as_ref())?;
            set(kVTCompressionPropertyKey_YCbCrMatrix, kCVImageBufferYCbCrMatrix_ITU_R_709_2.as_ref())?;
            // De simples souhaits.
            let _ = set(kVTCompressionPropertyKey_MaxFrameDelayCount, CFNumber::new_i64(AHEAD as i64).as_ref());
            let _ = set(kVTCompressionPropertyKey_RealTime, CFBoolean::new(false).as_ref());
            let _ = set(kVTCompressionPropertyKey_ExpectedFrameRate, CFNumber::new_i64(s.fps as i64).as_ref());
            ok(chip.session.prepare_to_encode_frames(), "Pas d'encodeur matériel")?;
            Ok(chip)
        }
    }

    pub fn push(&mut self, f: &Yuv, out: Out) -> Result<(), String> {
        let (w, h) = (self.shape.w as usize, self.shape.h as usize);
        // SAFETY: les deux couches sont verrouillées pendant l'écriture, et chaque ligne reste dans sa largeur.
        unsafe {
            let mut p = null_mut();
            let kind = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange;
            let empty = CFDictionary::<CFString, CFType>::empty();
            // Une image partageable avec la puce.
            let how = CFDictionary::<CFString, CFType>::from_slices(&[kCVPixelBufferIOSurfacePropertiesKey], &[empty.as_ref()]);
            ok(CVPixelBufferCreate(None, w, h, kind, Some(how.as_opaque()), NonNull::from(&mut p)), "image refusée")?;
            let p = CFRetained::from_raw(NonNull::new(p).ok_or("image refusée")?);
            ok(CVPixelBufferLockBaseAddress(&p, CVPixelBufferLockFlags(0)), "image verrouillée")?;
            let mut pairs = vec![0; f.u.len() * 2];
            weave(f, &mut pairs);
            for (plane, data) in [&f.y, &pairs].into_iter().enumerate() {
                let at = CVPixelBufferGetBaseAddressOfPlane(&p, plane) as *mut u8;
                let step = CVPixelBufferGetBytesPerRowOfPlane(&p, plane);
                for (i, row) in data.chunks_exact(w).enumerate() {
                    std::ptr::copy_nonoverlapping(row.as_ptr(), at.add(i * step), w);
                }
            }
            CVPixelBufferUnlockBaseAddress(&p, CVPixelBufferLockFlags(0));
            let fps = self.shape.fps as i32;
            let code = self.session.encode_frame(&p, CMTime::new(self.n, fps), CMTime::new(1, fps), None, null_mut(), null_mut());
            ok(code, "image refusée")?;
        }
        self.n += 1;
        self.waiting += 1;
        while self.waiting > 0 {
            let got = if self.waiting > AHEAD { self.due() } else { self.from.try_recv().ok() };
            match got {
                Some(b) => out(&b?)?,
                None if self.waiting > AHEAD => return Err("la puce ne répond plus".into()),
                None => break,
            }
            self.waiting -= 1;
        }
        Ok(())
    }

    /// La plus ancienne des images confiées.
    fn due(&mut self) -> Option<Packet> {
        if !self.holds {
            if let Ok(b) = self.from.recv_timeout(SOON) {
                return Some(b);
            }
            self.holds = true;
        }
        if let Ok(b) = self.from.try_recv() {
            return Some(b);
        }
        // SAFETY: appels documentés, sur une session ouverte.
        let code = unsafe { self.session.complete_frames(CMTime::new(self.n - 1 - AHEAD as i64, self.shape.fps as i32)) };
        ok(code, "image retenue").ok()?;
        self.from.recv_timeout(PATIENCE).ok()
    }

    pub fn finish(mut self, out: Out) -> Result<(), String> {
        // SAFETY: appel documenté sur une session ouverte.
        ok(unsafe { self.session.complete_frames(kCMTimeInvalid) }, "fin refusée")?;
        while self.waiting > 0 {
            let b = self.from.recv_timeout(PATIENCE).map_err(|_| "la puce ne répond plus")?;
            out(&b?)?;
            self.waiting -= 1;
        }
        Ok(())
    }
}

impl Drop for Chip {
    fn drop(&mut self) {
        // SAFETY: après cet appel, plus rien n'est livré à `_to`.
        unsafe {
            let _ = self.session.complete_frames(kCMTimeInvalid);
            self.session.invalidate();
        }
    }
}

/// Appelée par le système pour chaque image encodée, dans l'ordre.
unsafe extern "C-unwind" fn done(to: *mut c_void, _: *mut c_void, code: i32, _: VTEncodeInfoFlags, b: *mut CMSampleBuffer) {
    // SAFETY: c'est l'adresse donnée à la création, encore valide ; `b` l'est pendant l'appel.
    let (to, b) = unsafe { (&*(to as *const Sender<Packet>), b.as_ref()) };
    let got = ok(code, "encodage refusé").and_then(|()| unsafe { unpack(b.ok_or("image perdue")?) });
    let _ = to.send(got);
}

/// Une image du système, au format « Annex B ».
unsafe fn unpack(b: &CMSampleBuffer) -> Packet {
    // SAFETY: les tailles viennent du système, et les pointeurs restent valides tant que `b` existe.
    unsafe {
        let data = b.data_buffer().ok_or("image vide")?;
        let mut raw = vec![0u8; data.data_length()];
        let to = NonNull::new(raw.as_mut_ptr() as *mut c_void).ok_or("image vide")?;
        ok(data.copy_data_bytes(0, raw.len(), to), "image illisible")?;
        let desc = b.format_description().ok_or("réglages absents")?;
        let (mut count, mut wide) = (0usize, 0i32);
        ok(CMVideoFormatDescriptionGetH264ParameterSetAtIndex(&desc, 0, null_mut(), null_mut(), &mut count, &mut wide), "réglages illisibles")?;
        let wide = wide.clamp(1, 4) as usize;
        let mut out = Vec::with_capacity(raw.len() + 128);
        let mut rest = &raw[..];
        while rest.len() > wide {
            let n = rest[..wide].iter().fold(0, |n, b| n << 8 | *b as usize);
            let nal = rest.get(wide..wide + n).filter(|n| !n.is_empty()).ok_or("image abîmée")?;
            if nal[0] & 31 == 5 {
                for i in 0..count {
                    let (mut at, mut long) = (std::ptr::null(), 0);
                    ok(CMVideoFormatDescriptionGetH264ParameterSetAtIndex(&desc, i, &mut at, &mut long, null_mut(), null_mut()), "réglages illisibles")?;
                    out.extend([0, 0, 0, 1]);
                    out.extend(std::slice::from_raw_parts(at, long));
                }
            }
            out.extend([0, 0, 0, 1]);
            out.extend(nal);
            rest = &rest[wide + n..];
        }
        Ok(out)
    }
}
