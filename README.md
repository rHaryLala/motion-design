# Motion Design

Logiciel de motion design écrit en Rust, entièrement hors ligne, avec export 4K. On part d'un modèle, on glisse des effets et des animations sur les calques, on exporte.

## Utiliser

1. Choisis un format (9:16, 16:9 ou 1:1), puis un modèle.
2. Écris tes textes dans le panneau de droite et clique sur une photo pour mettre la tienne. Un PNG au fond transparent donne l'effet « découpé ».
3. Glisse ce que tu veux depuis la gauche :
   - une animation ou un effet sur un calque, dans l'image ou dans la timeline ;
   - un titre, une forme, un objet sur l'image ;
   - un modèle entre deux scènes.
4. Range calques et scènes en les glissant. La pastille entre deux scènes règle la transition.
5. **Exporter** : MP4 jusqu'en 4K, de 24 à 60 images par seconde, ou images PNG.

Pour un mouvement libre, active « Enregistrer un mouvement », avance dans le temps, puis déplace le calque. Le bouton « ? » rappelle les gestes et les raccourcis.

Le son, l'import de vidéos et le détourage automatique ne font pas partie de cette version.

## Compiler

Sous Windows, avec [Rust](https://rustup.rs) et les outils C++ de Visual Studio :

```
cargo build --release -p motion-app
```

Le programme se trouve ensuite dans `target\release\MotionDesign.exe`. Il n'a besoin d'aucun autre fichier.

Depuis Linux, `tools/windows.sh` fabrique le même programme et son archive dans `dist/`. Pour l'exécuter sous Linux, il faut aussi `libxkbcommon-x11`.

Les tests se lancent avec `cargo test`.

## Organisation

- `crates/motion-core` : modèle, animations, rendu, modèles prêts à l'emploi, export. Aucune dépendance à l'interface.
- `crates/motion-app` : l'application. L'aperçu et l'export passent par le même rendu.
- `docs/superpowers` : conception et plan.

## Ressources embarquées

Les polices sont sous licence SIL Open Font License, jointe dans `crates/motion-core/assets/fonts`. Les contours des terres viennent de Natural Earth (domaine public). Les objets (micro, fusée, trophée…) sont générés par `tools/objects.py`.
