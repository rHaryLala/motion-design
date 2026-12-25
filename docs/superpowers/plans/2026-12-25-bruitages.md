# Bruitages à glisser — plan

> Exécution dans cette session, sans sous-agents (choix déjà fait pour les étapes précédentes).

**But :** 16 bruitages fabriqués par le logiciel, à glisser sur un calque, une transition ou la ligne des sons.

**Architecture :** `sfx.rs` fabrique les sons, sans dépendre du reste ; `audio.rs` porte l'attache (`Cue`) ; `cue.rs` place les
sons attachés d'après les calques et les scènes ; l'application a un onglet, une ligne partagée et un panneau.

**Conception :** `docs/superpowers/specs/2026-12-25-bruitages-design.md`

## Contraintes

- Hors ligne, un seul `.exe`, seulement des DLL de Windows, aucune nouvelle dépendance. Textes en français, tutoiement.
- Un projet sans bruitage donne exactement le même son qu'avant ; un ancien projet s'ouvre.

## À surveiller (chaque ligne a son essai)

1. Montée posée sur un titre qui arrive tout de suite : elle commence au milieu, son moment fort reste juste (tâche 3).
2. Calque ou scène copiés, supprimés, puis annulés : pas de son orphelin ni en double (tâche 4).
3. Titre déplacé par « Caler sur le rythme » : le son le suit, et n'est jamais pris pour la musique (tâche 3).
4. Scène déplacée ou raccourcie au point de couper le calque : le son attaché au départ reste dans la scène (tâche 3).
5. Bruitage écouté pendant la lecture, ou sans carte son : rien ne se bloque (tâche 5).

### Tâche 1 — Les sons (`sfx.rs`)

**Fournit :** `Sfx::ALL: [Sfx; 16]`, `Sfx::label(self) -> &'static str`, `Sfx::group(self) -> &'static str`,
`Sfx::render(self) -> Take { frames: Vec<[f32; 2]>, hit: f64 }`.

- [x] Essais, pour chacun : 48 kHz, pas de valeur folle, crête ≤ 0,9, premier et dernier échantillons proches de zéro, pas de
      composante continue, volume ressenti dans une fourchette de 4 dB par groupe, moment fort à 30 ms près du plus fort,
      même son à chaque appel, somme mono sans perte de plus de 3 dB, médiums présents dans les impacts.
- [x] Mesure hors du dépôt : images des spectres, regardées une par une.

### Tâche 2 — L'écoute

- [x] Une vidéo d'écoute faite par le moteur : le nom et le numéro de chaque son arrivent avec lui, seul puis sur un titre.
- [x] **La personne écoute.** Réponse : tout garder, et pouvoir importer ses propres sons.

### Tâche 3 — L'attache (`audio.rs`, `cue.rs`, `model.rs`)

**Fournit :** `Sound.cue: Option<Cue>` (absent des anciens projets) ; `Cue { hit, on: Option<Hook>, nudge, from, to }` (la part du fichier gardée) ;
`Hook::{Enter(u64), Exit(u64), Scene(u64)}` ; `Project::place_cues()` ; `Sound::cue(id, audio, &Audio, hit, at)` ;
`Audio::strong(from, to) -> f64` ; `cue::ready(Sfx) -> (Arc<Audio>, f64)` ; `Project::unheard(&Sound) -> bool`.

- [ ] Essais : lignes 1, 3 et 4 ; moment fort retrouvé dans les 16 sons, rangés avec un silence devant ; enregistrement et ouverture ; calque caché muet ; son sans attache inchangé.

### Tâche 4 — Dans le document (`doc.rs`)

- [ ] Essais : ligne 2 ; bruitage posé, déplacé avec son calque, annulé et rétabli ; copié-collé avec le calque.

### Tâche 5 — L'interface (`library.rs`, `sounds.rs`, `timeline.rs`, `stage.rs`, `sound.rs`)

- [ ] Onglet « Sons », écoute au clic, dépôts, ligne partagée, panneau de droite, aide.
- [ ] Essais : rangement sur les lignes, décalage au glissement, ligne 5. Vérifier à l'écran.

### Tâche 5 bis — Mes sons (`mine.rs`)

- [ ] Copie dans le dossier du logiciel, noms en double, dossier entier, fichier illisible, retrait ; décodage hors de l'interface.

### Tâche 6 — Livrer

- [ ] Guide, version Windows, essai sous Wine (glisser, enregistrer, rouvrir, exporter), envoi.
