# Sous-titres automatiques — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task (inline, no sub-agents).

**Goal:** écouter une voix en français ou en anglais, sans internet, et en faire des sous-titres modifiables comme dans Premiere Pro.

**Architecture:** `motion-core/src/listen/` transforme un son en mots datés (mel → encodeur → décodeur TDT, avec `rten`).
`motion-core/src/captions/` range, découpe, situe et dessine les sous-titres ; `render()` les pose sur l'image finie. L'interface ajoute un
onglet, une piste dans la timeline et un panneau de réglages.

**Tech Stack:** Rust 2024, `rten` 0.28 (déjà présent), `tiny-skia`, egui 0.38. Aucune nouvelle dépendance.

**Spec:** `docs/superpowers/specs/2026-12-26-sous-titres-design.md`

## Global Constraints

- 100 % hors ligne, un seul `.exe`, seulement des DLL du système ; aucun fichier de plus de 50 Mo dans le dépôt.
- Textes et commentaires en français, identifiants en anglais ; pas de `cargo fmt`.
- `FORMAT_VERSION` passe à 12 ; un ancien projet s'ouvre sans sous-titres.
- Le rendu reste identique à l'octet près pour un projet sans sous-titres.
- Écouter ne fige jamais l'interface et s'annule en moins d'une seconde.

## Review Focus

1. Un son sans aucune parole (musique, silence) : message clair, projet inchangé.
2. Une vidéo coupée au milieu d'un sous-titre, puis rallongée : le sous-titre revient entier.
3. Un texte vidé, ou réduit à des espaces : le sous-titre disparaît proprement, sans bloc vide.
4. Un ordinateur sans assez de mémoire : message clair au lieu d'un arrêt brutal.
5. Un mot très long ou un format vertical étroit : le texte rétrécit, il ne sort jamais de l'image.

---

### Task 1 : le moteur d'écoute

**Files:** Create `tools/voix.py`, `crates/motion-voice/pieces/voix-*.bin`, `crates/motion-core/src/listen/{mod,mel,net}.rs`,
`crates/motion-core/examples/ecoute.rs`. Modify `lib.rs`, `audio.rs`.

**Produces:**
- `pub struct Heard { pub text: String, pub from: f64, pub to: f64 }` : un mot, sa ponctuation, ses instants dans le fichier.
- `pub fn listen(a: &Audio, span: (f64, f64), job: &Job) -> Result<Vec<Heard>, String>`
- `pub struct Job { stop: AtomicBool, done: AtomicU32 }` avec `cancel()`, `progress() -> f32`.

- [x] `mel.rs` : `pub fn mel(x: &[f32]) -> (usize, Vec<f32>)`, 128 bandes ; test contre des valeurs calculées par l'original (écart < 1e-3).
- [x] `tools/voix.py` : graphe en 8 bits (`DynamicQuantizeLinear` + `MatMulInteger`), convolutions 1 x 1 en produits, poids en morceaux.
- [x] `net.rs` : morceaux décompressés en parallèle ; test : même résultat que l'original sur un extrait synthétique, morceau abîmé refusé.
- [x] `mod.rs` : 16 kHz mono, passages de 24 s au plus coupés dans les silences, silences sautés, décodage TDT, mots datés.
- [x] `examples/ecoute.rs` : mesure sur les 170 enregistrements ; attendu ≤ 4,8 % par groupe, et vitesse à 4 cœurs, sans AVX-512.
- [x] Commit.

### Task 2 : la piste dans le projet

**Files:** Create `crates/motion-core/src/captions/{mod,cut,place}.rs`. Modify `model.rs`.

**Produces:**
- `Project.captions: Option<Track>` ; `Track { items: Vec<Caption>, look: Look, shown: bool, locked: bool, arranged: bool }`
- `Caption { id: u64, text: String, from: f64, to: f64, of: Option<Source>, said: Vec<[f64; 2]>, look: Option<Look> }`
- `enum Source { Video(u64), Sound(u64) }`
- `Project::passages(&self, of: Source) -> Vec<Passage>` ; `Passage::time(u) -> f64`, `Passage::source(t) -> f64`
- `Project::subtitles(&self) -> Vec<Shown>` ; `Shown { id, start, end, said: Vec<f64>, piece: usize }`, triés, sans chevauchement
- `Project::caption_words(&mut self, of, words: &[Heard], span)`, `recut()`, `split_caption(id, t)`, `join_caption(id)`,
  `trim_caption(id, piece, Edge, t)`, `move_caption(id, piece, t)`, `write_caption(id, &str)`, `add_caption(t) -> u64`, `replace_words(old, new) -> usize`

- [ ] Tests d'abord, un par règle de la conception : suivre une vidéo déplacée, coupée, ralentie, dupliquée ; rallonger ramène ; corriger
  garde les instants ; couper partage les mots ; fusionner les réunit ; jamais de chevauchement ; texte vide supprime ; ancien projet s'ouvre.
- [ ] Découpage : `fn cut(words: &[Heard], room: &dyn Fn(&[..]) -> bool, look: &Look) -> Vec<Range<usize>>` ; fins de phrase et silences de
  plus de 0,6 s d'abord, puis le point de coupe le moins gênant ; jamais un article ou une préposition seule en fin de bloc si on peut l'éviter.
- [ ] Commit.

### Task 3 : les cinq styles

**Files:** Create `captions/draw.rs`, `captions/look.rs`. Modify `render.rs`.

**Produces:** `Look::new(Style, w, h)`, `pub fn draw(dst: &mut Pixmap, p: &Project, t: f64, k: f32)`, `pub fn area(p, id, t) -> Option<Box2>`.

- [ ] Tests : lisible sur blanc et sur noir (écart de clarté autour des lettres), même image à toutes les tailles, reste dans l'image avec un
  mot de 60 lettres, rien de dessiné entre deux sous-titres, projet sans sous-titres identique.
- [ ] Planche des cinq styles sur de vraies photos, regardée et corrigée.
- [ ] Commit.

### Task 4 : modifier comme dans Premiere Pro

**Files:** Create `motion-app/src/ui/captions.rs`, `motion-app/src/hear.rs`. Modify `timeline.rs`, `inspector.rs`, `library.rs`,
`stage.rs`, `sounds.rs`, `voice.rs`, `app.rs`, `doc.rs`.

- [ ] Écoute en arrière-plan, avancée, annulation, erreurs en clair, mémoire vérifiée avant de charger.
- [ ] Onglet, piste, réglages, glisser dans l'aperçu, raccourcis existants (couper, supprimer, annuler) étendus aux sous-titres.
- [ ] « Écouter ma voix » dans « Caler les mots sur ma voix » : aligne les mots entendus sur le texte écrit, ou l'écrit s'il est vide.
- [ ] Tests du document (annuler, couper, fusionner), puis essai à la main de chaque geste.
- [ ] Commit.

### Task 5 : livraison

- [ ] Suite complète, zip Windows, essai sous Wine sans internet : écouter, corriger, étirer, exporter ; heure des mots vérifiée dans le MP4.
- [ ] Guide, LISEZMOI, README avec les auteurs du moteur ; vidéo de démonstration ; envoi.
