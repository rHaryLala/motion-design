# Pinceau sur les vidéos — plan

> Exécution dans cette session, sans sous-agents (choix déjà fait pour les étapes précédentes).

**But :** peindre une fois sur une image de vidéo pour garder ou effacer ; la correction suit ce qui a été peint.

**Architecture :** `video/flow.rs` compare deux petites images et dit d'où vient chaque point ; `video/trail.rs` calcule et
range ces cartes, les enchaîne depuis l'image peinte et décide où un trait s'arrête ; `video/book.rs` porte ce que
`matte.rs` et `trail.rs` ont en commun (demandes, avancement, fichier) ; `cut/mod.rs` pose un trait déplacé.

**Conception :** `docs/superpowers/specs/2026-12-25-pinceau-video-design.md`

## Contraintes

- Hors ligne, un seul `.exe`, seulement des DLL de Windows, aucune nouvelle dépendance. Textes en français, tutoiement.
- Une photo retouchée, ou une vidéo sans trait, donne exactement la même image qu'avant.
- Un ancien projet s'ouvre ; ses traits de photo restent.

## À surveiller (chaque ligne a son essai)

1. Coupure de plan dans la vidéo : le trait s'arrête à la coupure, il n'abîme pas la suite (tâche 2).
2. Export lancé avant la fin du suivi : il attend, aucune image sans sa correction, et l'annulation répond (tâche 3).
3. Clip coupé, déplacé ou ralenti après la retouche : la correction reste sur la même chose (tâche 3).
4. Vidéo tournée (téléphone) : le trait est au bon endroit (tâche 2).
5. Vidéo remplacée : les traits disparaissent ; « Garder » puis « Supprimer » : ils reviennent (tâche 4).

### Tâche 1 — Le mouvement entre deux images (`video/flow.rs`)

**Fournit :** `Small::new(&Pixmap) -> Small` (clarté, 192 de côté au plus, réduite de moitié en moitié) ;
`flow(a: &Small, b: &Small) -> Grid<2>` : pour chaque case de `a`, déplacement vers `b` en proportion de l'image ;
`Small::thumb() -> Grid<1>` de la taille des cartes.

- [ ] Essais : décor glissé de 7 pixels, retrouvé à 0,5 pixel près ; objet qui bouge devant un décor immobile, chacun
      avec son mouvement ; deux images identiques → zéro ; image unie → zéro, sans valeur folle.
- [ ] Mesure hors du dépôt : même clip que la conception, au moins aussi juste que la référence à 2 % près ; moins de 15 ms. (4,4 ms.)

### Tâche 2 — Suivre un trait (`video/book.rs`, `video/trail.rs`, `cut/mod.rs`)

**Fournit :** `When { at: f64, from: Option<f64>, to: Option<f64> }`, `Touch.when: Option<When>` ;
`Paint::touch_moved(&Touch, &Grid<3>)` (déplacement, confiance) ;
`Book` (demandes, avancement, reprise, fichier) utilisé par `Matte` sans rien changer à ses résultats ;
`Trail::{need, progress, error, place(&Touch, rank) -> Place, reach(&Touch) -> Reach}`,
`Place { Here(Arc<Grid<3>>), Gone, Unknown }`, `Reach { from: f64, to: f64, sure: bool }`.

- [ ] Essais : lignes 1 et 4 ; un carré qui traverse l'image est suivi en avant et en arrière à 2 % près ; bornes
      respectées, borne tirée au-delà de la perte respectée ; reprise depuis le dossier sans recalcul ; tous les essais de
      `matte` passent sans être modifiés.

### Tâche 3 — Dans le rendu et l'export (`video/mod.rs`, `want.rs`, `model.rs`, `export.rs`)

**Fournit :** `Video::{find_trail(who, ranks, start, dir), trail_progress, trail_error, reach(&Touch), instants()}`,
`Project::brushed(times) -> BTreeMap<u64, Vec<(f64, f64)>>`, `Want::Trail`, format 7.

- [ ] Essais : lignes 2 et 3 ; effacer puis garder au même endroit ; image entre deux images analysées ; couleur unie ;
      aller-retour du projet avec les bornes ; ancien projet.

### Tâche 4 — L'interface (`ui/retouch.rs`, `ui/film.rs`, `inspector.rs`, `doc.rs`, `app.rs`)

**Fournit :** la fenêtre avec bande, lecture et barres des traits ; bouton pour une vidéo ; aide.

- [ ] Essais : trait posé à l'image regardée ; bord tiré, trait supprimé, annulés et rétablis ; ligne 5. Vérifier à l'écran.

### Tâche 5 — Livrer

- [ ] Guide, version Windows, essai sous Wine, durée du suivi, envoi.
