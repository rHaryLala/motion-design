//! Encodage du son en AAC-LC, le format que tous les lecteurs de MP4 savent lire.

use crate::audio::{Frame, Mix, RATE, to_i16};
use fdk_aac::enc::{AudioObjectType, BitRate, ChannelMode, Encoder, EncoderError, EncoderParams, Transport};

/// Échantillons par paquet.
pub const PACKET: usize = 1024;

pub struct Aac {
    pub packets: Vec<Vec<u8>>,
    /// Description du flux attendue par les lecteurs.
    pub config: Vec<u8>,
    /// Échantillons de silence que l'encodeur ajoute au début : le lecteur doit les sauter.
    pub delay: u32,
    /// Durée utile, en échantillons.
    pub samples: u64,
    pub bitrate: u32,
}

/// Encode les `samples` premiers échantillons du mélange.
pub fn encode(mix: &Mix, samples: u64, bitrate: u32) -> Result<Aac, String> {
    let bad = |e: EncoderError| format!("Encodage du son impossible : {e}");
    let enc = Encoder::new(EncoderParams {
        bit_rate: BitRate::Cbr(bitrate),
        sample_rate: RATE,
        transport: Transport::Raw,
        channels: ChannelMode::Stereo,
        audio_object_type: AudioObjectType::Mpeg4LowComplexity,
    })
    .map_err(bad)?;
    let info = enc.info().map_err(bad)?;
    if info.frameLength as usize != PACKET {
        return Err("Encodage du son impossible : réglage inattendu.".into());
    }
    let need = (samples + info.nDelay as u64).div_ceil(PACKET as u64) as usize;
    let mut packets = Vec::with_capacity(need);
    let mut out = vec![0; (info.maxOutBufBytes as usize).max(8192)];
    let mut block: Vec<Frame> = vec![[0.0; 2]; PACKET];
    let mut at = 0;
    // Le silence qui suit la fin pousse les derniers paquets hors de l'encodeur.
    while packets.len() < need {
        mix.read(at, &mut block);
        at += PACKET as u64;
        let pcm: Vec<i16> = to_i16(&block).flatten().collect();
        let mut left = &pcm[..];
        while !left.is_empty() {
            let r = enc.encode(left, &mut out).map_err(bad)?;
            if r.output_size > 0 && packets.len() < need {
                packets.push(out[..r.output_size].to_vec());
            }
            if r.input_consumed == 0 && r.output_size == 0 {
                return Err("Encodage du son impossible : l'encodeur s'est arrêté.".into());
            }
            left = &left[r.input_consumed..];
        }
        if at > samples + 64 * PACKET as u64 {
            return Err("Encodage du son impossible : paquets manquants.".into());
        }
    }
    let config = info.confBuf[..(info.confSize as usize).min(info.confBuf.len())].to_vec();
    Ok(Aac { packets, config, delay: info.nDelay, samples, bitrate })
}
