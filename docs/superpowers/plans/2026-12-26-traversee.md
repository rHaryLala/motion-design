# La traversée de photos — plan

> Exécution dans cette session, tâche par tâche, tests d'abord.

**But :** la caméra avance dans un nuage de photos et de vidéos, jusqu'à une grande image où l'année tourne.
**Conception :** docs/superpowers/specs/2026-12-26-traversee-design.md

## Contraintes

- 100 % hors ligne, un seul `.exe`, aucune dépendance de plus. `FORMAT_VERSION` reste 10 (jamais livrée).
- Une scène sans avancée donne exactement la même image qu'avant.
- Textes et commentaires en français, identifiants en anglais, sans rustfmt.

## À surveiller

- Une seule photo, ou soixante ; photos très hautes ou très larges ; fichiers illisibles dans le lot.
- Carte juste derrière la caméra : ni division par zéro, ni image gigantesque.
- Cliquer, tirer, viser une carte grossie : la souris tient bien ce qu'on voit.
- Étiquette posée sur une carte ; format changé ; durée changée ; scène dupliquée.
- Plusieurs vidéos à la fois : l'aperçu reste utilisable.

## Tâche 1 : l'avancée et la profondeur

`cloud.rs` : `Lens { zoom, blur, alpha }`, `Scene::advance(lt) -> f32`, `Scene::reached(depth) -> f64`, `Scene::depth_at(lt) -> f32`,
`Scene::lens(&Layer, lt) -> Option<Lens>` (rien : derrière la caméra), `Scene::order() -> Vec<usize>`.
`model.rs` : `Scene.travel`, `Layer.depth`. `render.rs` : `content` suit `order` et applique la loupe.

- [x] Tests : taille vraie au moment voulu ; grossit toujours ; flou puis disparition ; ordre du loin au proche ; carte excentrée qui
      s'éloigne du centre ; scène sans avancée identique au pixel ; image rendue avec une carte loin puis près.
- [x] Code, tests verts, commit.

## Tâche 2 : le placement

`cloud.rs` : `Seat { pos, size, depth }`, `seats(ratios: &[f32], w, h) -> (f32, Vec<Seat>)` (le chemin et les places).

- [x] Tests, dans les trois formats, de 1 à 60 cartes : aucune sur le centre, toutes visibles au moment où on les atteint, toutes
      sorties à la fin, tailles variées, proportions des photos gardées, deux voisines de profondeur dans des directions différentes.
- [x] Code, tests verts, commit.

## Tâche 3 : les chiffres qui tournent, et le modèle

`TextProps.next: Option<Next { text, at, dur }>` ; `scene.rs` : lettres communes en place, les autres montent et sortent, les nouvelles
arrivent d'en dessous. Police Zilla Slab. `templates/cloud.rs` : « Rétrospective ».

- [x] Tests : « 2026 » → « 2027 » ne bouge que le dernier chiffre ; « 9 » → « 10 » ; avant et après, l'image est celle du texte seul ;
      le modèle passe les essais communs dans les trois formats.
- [x] Code, tests verts, vue à l'écran, commit.

## Tâche 4 : interface

`doc.rs` : `pour(Vec<Media>)` (ajoute en nuage, retire les exemples), `spread()` (replace toutes les cartes). `stage.rs` : clic, poignées et
dépôt à travers la loupe. `app.rs` : plusieurs fichiers d'un coup. `inspector.rs` : « Traversée » (scène), « Profondeur » (calque), « Devient »
(texte). `timeline.rs` : repère du moment où la caméra atteint la carte, partie hachurée une fois derrière.

- [x] Tests de `doc` : verser 6 photos remplace les exemples ; en ajouter 2 garde les places des autres ; fichier illisible ignoré ; annuler
      revient d'un coup ; étiquette sur une carte ; clic sur une carte grossie.
- [x] Code, tests verts, essai à la souris, aperçu mesuré avec plusieurs vidéos, commit.

## Tâche 5 : finition

- [x] README, LISEZMOI, planche des modèles, version Windows essayée, commit.
