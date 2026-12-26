# L'étiquette qui suit un objet — plan

> Exécution dans cette session, tâche par tâche, tests d'abord.

**But :** un calque reste collé à un point d'une vidéo ; un élément « Étiquette » (bandeau, trait, point) s'en sert.
**Conception :** docs/superpowers/specs/2026-12-26-etiquette-design.md

## Contraintes

- 100 % hors ligne, un seul `.exe`, aucune dépendance de plus.
- `FORMAT_VERSION` 10 ; un projet de version 9 donne exactement la même image.
- Textes et commentaires en français, identifiants en anglais, sans rustfmt.

## À surveiller

- Point posé tout au bord de l'image, ou sur une surface unie (ciel, mur blanc) : pas d'arrêt brutal, une perte annoncée.
- Vidéo couchée par un téléphone (tournée d'un quart de tour), à cadence variable, ou qui tourne en boucle.
- Vidéo introuvable, supprimée ou remplacée pendant que l'étiquette la suit.
- Étiquette copiée, collée dans une autre scène ou un autre projet, scène dupliquée, format changé (9:16 → 16:9).
- Titre vide, très long, ou sur plusieurs lignes ; point tiré de l'autre côté du titre.

## Tâche 1 : suivre un point d'une image à l'autre

`video/spot.rs`, sans fichier : `Gray::new(w, h, Vec<u8>)`, `Spot::new(&Gray, x, y) -> Spot`,
`Spot::next(&mut self, &Gray) -> Step { x, y, scale, seen }` (positions en pixels de l'image réduite).
Aspect de départ cherché du flou au net, puis affiné (place, taille, rotation), avec une ressemblance qui ignore la lumière.
L'aspect n'est renouvelé que lentement ; une chute rapide veut dire « caché », et l'on cherche alors autour de l'endroit prévu.

- [x] Tests, sur images fabriquées : objet de 16 points sur 640 qui file à 12 points par image, à moins d'un point près ;
      objet immobile, tremblement sous 0,05 point ; rotation de 90° et grossissement × 2 ; lumière qui baisse de moitié ;
      passage derrière un poteau, perdu puis retrouvé ; objet qui sort de l'image, ou changement de plan : perdu ;
      surface unie : aucun mouvement inventé.
- [x] Code, tests verts, commit.

## Tâche 2 : le trajet dans une vidéo, en tâche de fond

`video/path.rs` : `Mark { at: f64, x: f32, y: f32 }`, `Quest { marks, from, to }`, `Paths` (un par vidéo) :
`need(who, Vec<Quest>)`, `progress(who)`, `error()`, `at(marks, rank) -> Held { x, y, scale, seen, sure }`.
En avant puis en arrière depuis chaque point ; entre deux points, on passe de l'un à l'autre là où ils sont d'accord ;
fondu de 0,2 s aux pertes. Résultat gardé en `.point` à côté des copies légères. `Want::Path` refait l'aperçu.

- [x] Tests : `suivi.mp4` et `suivi-telephone.mp4` suivis à 1 % près, dans les deux sens, perdus au changement de plan ;
      deux points qui se contredisent : la correction l'emporte sans saut ; résultat relu la fois suivante ; demande abandonnée.
- [x] Code, tests verts, commit.

## Tâche 3 : accrocher un calque

`model.rs` : `Follow { on: u64, marks: Vec<Mark>, grow: bool }`, `Layer.follow: Option<Follow>` ; `pos` est alors
l'écart au point suivi. `scene.rs` : `resolve(p, l, t) -> Cow<Layer>` appelé par `build` et `layer_proj`,
`source_at(p, l, t, (x, y)) -> Option<(f32, f32)>` et son inverse `spot_at`. `Project::quests(times)`, export qui attend.

- [x] Tests : calque collé au carré de `suivi.mp4` dans l'image exportée, vidéo déplacée, agrandie, inclinée, cadrée, coupée
      en deux, ralentie ; copie de scène et insertion gardent le lien ; format changé ; vidéo introuvable ; version 9 identique.
- [x] Code, tests verts, commit.

## Tâche 4 : l'étiquette

`Kind::Label(LabelProps { title, note, font, weight, size, ink, line, arm, left, pin, draw_in, draw_out })`, dans `label.rs` : origine au
point, `arm` jusqu'au bout du trait. `Element::Label`.

- [x] Tests : tracé dans l'ordre (point, trait, bandeau, textes) et à l'envers à la fin ; titre à gauche ou à droite sans
      croiser le trait ; titre vide ; `pin` : le titre ne bouge pas, le point suit ; couleurs dans la palette.
- [x] Code, tests verts, vue à l'écran dans les trois formats, commit.

## Tâche 5 : interface

`doc.rs` : `attach(id, at, t)`, `aim(id, at, t)` (poser ou corriger), `release(id)`. `ui/stage.rs` : point à tirer, choix de l'objet au clic,
étiquette lâchée sur une vidéo. `ui/inspector.rs` : sections « Étiquette » et « Suivre un objet ». `ui/timeline.rs` : points
posés et passages perdus sur la barre (`follow::trace`).

- [x] Tests de `doc` : lâcher sur une vidéo accroche ; tirer le point ajoute une correction ; décrocher ou supprimer la vidéo
      laisse le calque en place ; dupliquer ne décolle pas le point ; annuler revient en arrière.
- [x] Code, tests verts, essai à la souris, commit.

## Tâche 6 : finition

- [x] Essai sur de vraies vidéos, vitesse du calcul mesurée, README et LISEZMOI, commit.
