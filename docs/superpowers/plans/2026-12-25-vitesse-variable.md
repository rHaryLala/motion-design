# Vitesse variable — plan

> Exécution dans cette session, sans sous-agents (choix déjà fait pour les étapes précédentes).

**But :** faire varier la vitesse d'une vidéo pendant qu'elle joue, avec quatre mouvements tout prêts.

**Architecture :** `ramp.rs` décrit un mouvement (`Ramp`) et la courbe qui en découle (`Course`). `Take` passe par
elle dès qu'un mouvement est posé ; aperçu, export, son et timeline n'utilisent que `Take`.

**Conception :** `docs/superpowers/specs/2026-12-25-vitesse-variable-design.md`

## Contraintes

- Hors ligne, un seul `.exe`, aucune nouvelle dépendance. Textes en français, tutoiement.
- Sans mouvement, résultat identique à avant.

## À surveiller (chaque ligne a son essai)

1. Couper, rogner, boucler une vidéo en mouvement : la même image au même instant (tâche 1).
2. Action au bord du passage, ou passage très court : ni saut, ni barre qui disparaît (tâche 1).
3. Son calé sur l'image pendant toute la variation, sans claquement (tâche 2).
4. Vidéo remplacée par une plus courte : le mouvement tombe toujours dedans (tâche 3).
5. Barre plus longue que la scène : en tirant le repère, on voit quand même l'image de l'action (tâche 3).

### Tâche 1 — Le mouvement et sa courbe (`ramp.rs`, `model.rs`)

**Fournit :** `RampKind { Action, SlowStart, SlowEnd, Pulses }` avec `ALL` et libellés ; `Ramp { kind, at, force, size }`,
`Ramp::new(kind, from, to, seen: Option<f64>)` ; `Pace { speed, ramp }`, `Pace::course() -> Course` ;
`Course::{screen(u), file(x), speed(u)}` ; `Take.ramp`, `Take::pace()`, `Take::passage(len, total) -> (f64, f64)`,
`Take::move_to(from)`, `Take::when(u) -> f64` ; `Scene::set_ramp(id, Option<Ramp>, total)`.

- [ ] Essais : aller-retour exact, vitesse sans saut, lent là où il faut, lignes 1 et 2, format 5.

### Tâche 2 — Son et image (`pace.rs`, `audio.rs`, `video/mod.rs`)

**Fournit :** `Paced::new(Arc<Audio>, Pace)`, `Paced::pace()` ; `Video::{paced, paced_ready, tune}` prennent des `Pace`.

- [ ] Essais : note constante pendant la variation ; tops aux instants de la courbe ; export numéroté conforme à la courbe.

### Tâche 3 — L'interface (`film.rs`, `timeline.rs`, `library.rs`, `doc.rs`, `inspector.rs`, `app.rs`)

**Fournit :** `Effect::Ramp(RampKind)` ; `Doc::set_ramp(id, Option<Ramp>)`, `Doc::add_ramp(id, kind, t)` ; section
« Mouvement » ; courbe sur la barre.

- [ ] Essais : dépôt sur l'image affichée, lignes 4 et 5, annulation en une étape. Vérifier à l'écran.

### Tâche 4 — Livrer

- [ ] Guide, version Windows, essai sous Wine, envoi.
