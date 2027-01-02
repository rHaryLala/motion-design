//! Le réseau qui reconnaît les mots, en français, en anglais et dans d'autres langues d'Europe. Il est livré dans le
//! logiciel et calcule sur le processeur ; `tools/voix.py` le prépare et décrit son format.
//!
//! D'après « Parakeet TDT 0.6b v3 » de NVIDIA, réentraîné par moondream, licence CC BY 4.0. Les poids ont été arrondis.

use super::mel::{BANDS, HOP, RATE};
use flate2::read::ZlibDecoder;
use rten::{Model, ModelOptions, NodeId, RunOptions, ThreadPool, ValueOrView};
use rten_tensor::{NdTensor, prelude::*};
use std::io::Read;
use std::sync::Arc;

const MAGIC: &[u8] = b"MDVOIX01";
/// Mémoire du décodeur : deux couches de 640 nombres.
const STATE: [usize; 3] = [2, 1, 640];
/// Colonnes du son par pas du réseau.
const FOLD: usize = 8;
/// Durée d'un pas, en secondes.
pub const STEP: f64 = (FOLD * HOP) as f64 / RATE as f64;
/// Morceaux de mots écrits au plus sur un même pas : au-delà, le réseau tourne en rond.
const BURST: usize = 10;

pub struct Ear {
    encoder: Model,
    decoder: Model,
    /// Morceaux de mots. « ▁ » marque le début d'un mot.
    pub pieces: Vec<String>,
    /// Ceux d'une autre écriture que la nôtre. Le moteur y tombe parfois pendant un chant, et invente des mots.
    strange: Vec<usize>,
    pool: Arc<ThreadPool>,
    ports: Ports,
}

struct Ports {
    enc_in: [NodeId; 2],
    enc_out: NodeId,
    dec_in: [NodeId; 5],
    dec_out: [NodeId; 3],
}

/// Un morceau de mot, et les pas du réseau où il commence et finit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Token {
    pub id: usize,
    pub from: usize,
    pub to: usize,
}

/// Une lettre qui ne sert ni au français, ni à l'anglais, ni à leurs voisins.
fn foreign(c: char) -> bool {
    c.is_alphabetic() && !matches!(c, '\0'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}')
}

impl Ear {
    /// `cores` : nombre de cœurs à employer.
    pub fn load(cores: usize) -> Result<Ear, String> {
        let all = motion_voice::pieces().map_err(|_| damaged())?;
        let p = unpack(&all.iter().map(|p| &**p).collect::<Vec<_>>())?;
        let read = |graph: Vec<u8>, data: Vec<u8>| {
            let mut o = ModelOptions::with_all_ops();
            o.external_data("poids.data", data).load(graph).map_err(|e| format!("Moteur d'écoute illisible : {e}"))
        };
        let (encoder, decoder) = (read(p.encoder, p.encoder_data)?, read(p.decoder, p.decoder_data)?);
        let port = |m: &Model, name: &str| m.node_id(name).map_err(|_| damaged());
        let ports = Ports {
            enc_in: [port(&encoder, "audio_signal")?, port(&encoder, "length")?],
            enc_out: port(&encoder, "outputs")?,
            dec_in: [
                port(&decoder, "encoder_outputs")?,
                port(&decoder, "targets")?,
                port(&decoder, "target_length")?,
                port(&decoder, "input_states_1")?,
                port(&decoder, "input_states_2")?,
            ],
            dec_out: [port(&decoder, "outputs")?, port(&decoder, "output_states_1")?, port(&decoder, "output_states_2")?],
        };
        let pieces: Vec<String> = String::from_utf8(p.words).map_err(|_| damaged())?.lines().map(String::from).collect();
        let strange = (0..pieces.len()).filter(|i| pieces[*i].contains(foreign)).collect();
        Ok(Ear { encoder, decoder, pieces, strange, pool: Arc::new(ThreadPool::with_num_threads(cores.max(1))), ports })
    }

    /// Reconnaît un passage donné par ses colonnes de 128 bandes.
    pub fn hear(&self, mel: &[f32], n: usize) -> Result<Vec<Token>, String> {
        if n < FOLD {
            return Ok(Vec::new());
        }
        let fail = |e: &dyn std::fmt::Display| format!("L'écoute a échoué : {e}");
        let opts = || Some(RunOptions::default().with_thread_pool(Some(self.pool.clone())));
        let x = rten_tensor::NdTensorView::from_data([1, BANDS, n], mel);
        let len = NdTensor::from_data([1], vec![n as i32]);
        let ports = &self.ports;
        let given = vec![(ports.enc_in[0], ValueOrView::from(x)), (ports.enc_in[1], len.view().into())];
        let y = self.encoder.run(given, &[ports.enc_out], opts()).map_err(|e| fail(&e))?;
        let y: NdTensor<f32, 3> = y.into_iter().next().unwrap().try_into().map_err(|e| fail(&e))?;
        let [_, depth, steps] = y.shape();

        let blank = self.pieces.len() - 1;
        let mut state = [NdTensor::<f32, 3>::zeros(STATE), NdTensor::<f32, 3>::zeros(STATE)];
        let (mut out, mut last, mut t, mut burst) = (Vec::new(), blank, 0, 0);
        let one = NdTensor::from_data([1], vec![1i32]);
        while t < steps {
            let frame = NdTensor::from_fn([1, depth, 1], |[_, d, _]| y[[0, d, t]]);
            let target = NdTensor::from_data([1, 1], vec![last as i32]);
            let [a, b, c, d, e] = ports.dec_in;
            let given: Vec<(NodeId, ValueOrView)> = vec![
                (a, frame.view().into()),
                (b, target.view().into()),
                (c, one.view().into()),
                (d, state[0].view().into()),
                (e, state[1].view().into()),
            ];
            let r = self.decoder.run(given, &ports.dec_out, opts()).map_err(|e| fail(&e))?;
            let mut r = r.into_iter();
            let mut next = || -> Result<_, String> { Ok(r.next().unwrap()) };
            let score: NdTensor<f32, 4> = next()?.try_into().map_err(|e| fail(&e))?;
            let mut score: Vec<f32> = score.iter().copied().collect();
            if score.len() <= blank + 1 {
                return Err(fail(&"taille inattendue"));
            }
            self.strange.iter().for_each(|i| score[*i] = f32::NEG_INFINITY);
            let best = |s: &[f32]| s.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |b| b.0);
            let (id, mut skip) = (best(&score[..=blank]), best(&score[blank + 1..]));
            if id != blank {
                out.push(Token { id, from: t, to: (t + skip).min(steps) });
                last = id;
                state = [next()?.try_into().map_err(|e| fail(&e))?, next()?.try_into().map_err(|e| fail(&e))?];
                burst += 1;
            }
            if skip == 0 && (id == blank || burst >= BURST) {
                skip = 1;
            }
            if skip > 0 {
                burst = 0;
            }
            t += skip;
        }
        Ok(out)
    }
}

struct Parts {
    encoder: Vec<u8>,
    decoder: Vec<u8>,
    words: Vec<u8>,
    encoder_data: Vec<u8>,
    decoder_data: Vec<u8>,
}

fn damaged() -> String {
    "Moteur d'écoute abîmé".into()
}

/// Ouvre les morceaux, tous en même temps.
fn unpack(files: &[&[u8]]) -> Result<Parts, String> {
    let first = files.first().and_then(|f| f.strip_prefix(MAGIC)).ok_or_else(damaged)?;
    let int = |i: usize| first.get(i * 4..i * 4 + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).ok_or_else(damaged);
    let n = int(0)?;
    if n != files.len() {
        return Err(damaged());
    }
    let sizes: Vec<usize> = (1..=n).map(int).collect::<Result<_, _>>()?;
    let parts: Vec<usize> = (n + 1..n + 6).map(int).collect::<Result<_, _>>()?;
    let total: usize = sizes.iter().sum();
    if total != parts.iter().sum::<usize>() || total > 1 << 31 {
        return Err(damaged());
    }
    let body = first.get((n + 6) * 4..).ok_or_else(damaged)?;
    let mut data = vec![0u8; total];
    let fine = std::thread::scope(|s| {
        let mut rest = &mut data[..];
        let mut jobs = Vec::new();
        for (i, size) in sizes.iter().enumerate() {
            let (here, after) = std::mem::take(&mut rest).split_at_mut(*size);
            rest = after;
            let src = if i == 0 { body } else { files[i] };
            jobs.push(s.spawn(move || ZlibDecoder::new(src).read_exact(here).is_ok()));
        }
        jobs.into_iter().all(|j| j.join().unwrap_or(false))
    });
    if !fine {
        return Err(damaged());
    }
    // Les poids de l'encodeur, de loin les plus lourds, restent en place.
    let mut tail = data.split_off(parts[0]);
    data.shrink_to_fit();
    let mut cut = |n: usize| {
        let after = tail.split_off(n);
        std::mem::replace(&mut tail, after)
    };
    let (decoder_data, encoder, decoder, words) = (cut(parts[1]), cut(parts[2]), cut(parts[3]), cut(parts[4]));
    Ok(Parts { encoder, decoder, words, encoder_data: data, decoder_data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_engine_is_refused() {
        assert!(unpack(&[]).is_err());
        assert!(unpack(&[b"autre chose"]).is_err());
        let all = motion_voice::pieces().unwrap();
        let mut p: Vec<&[u8]> = all.iter().map(|p| &**p).collect();
        assert!(unpack(&p[..5]).is_err());
        p[3] = &p[3][..p[3].len() / 2];
        assert!(unpack(&p).is_err());
    }
}
