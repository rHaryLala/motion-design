# Une vraie caméra, et de la profondeur

Demande : « Je ne vois [pas] l'effet de caméra comme sur After Effects, les effets de profondeur, etc. »
Approuvé le 26 décembre 2026 (« Construire la caméra ») sur une maquette vidéo de 16 s et une maquette de l'écran.

## Pourquoi

La seule caméra du logiciel est celle de « Rétrospective », qui avance tout droit. Les modèles Zurcher restent plats.
La personne vient d'After Effects et veut y retrouver ses gestes ; ceux qui débutent doivent réussir en un clic.

## Ce qui a été choisi

1. Seulement des mouvements tout prêts : simple, mais ce n'est pas After Effects.
2. Seulement une caméra libre : complet, mais décourageant.
3. **Retenu** : des mouvements prêts qui posent une vraie ligne « Caméra » dans la timeline, dont les images clés se
   modifient ensuite à la main (« Libre »).

## La règle qui tient tout

**Caméra au repos, l'image est exactement celle d'avant**, quelle que soit la profondeur des calques. La place, la
taille et les animations d'un calque se règlent à plat, comme aujourd'hui ; sa profondeur ne se voit que quand la
caméra bouge. Ajouter une caméra, éloigner un calque, changer de format : rien ne saute.

## Modèle

- `Scene.camera: Option<Camera>`. Rien : tout est comme avant (anciens projets compris).
- `Camera` : `id`, `make: Option<Make>` (mouvement prêt), `path: Anim<Pose>` (caméra libre), `blur` (flou autour, 0..1),
  `focus: Vec<Focus { t, on }>` (net sur tel calque à partir de `t`), `shake` (tremblement, 0..1).
- `Pose` : `x, y, z` (dans l'unité où 1 est la distance du regard à l'image), `pan`, `tilt`, `roll` (degrés), `zoom`.
- `Make` : `kind` (Avancer, Reculer, Glisser, Monter, Tourner, Plongée, À l'épaule), `force` 0..1, `flip` (dans l'autre
  sens), `quick` (« Rapide puis douce » plutôt que « Régulière »). Le chemin d'un mouvement prêt se calcule : il suit
  toujours la durée de la scène. Le passer en « Libre » écrit ses images clés.
- `Layer.away: f32` : profondeur, −0,75 (tout près) à 4 (très loin), 0 = sur l'image. `Layer.still: bool` : ne bouge
  pas avec la caméra.
- `FORMAT_VERSION` passe à 14.
- `travel`/`depth` (« Traversée ») restent tels quels. Une scène a une traversée **ou** une caméra, pas les deux.

## Image

- Un calque à la distance `d = 1 + away` est agrandi d'autant : au repos, la perspective l'annule. Son inclinaison 3D
  garde au repos l'aspect qu'elle a à plat.
- Dessin du plus loin au plus proche ; à égalité, l'ordre de la liste. Un calque qui en suit un autre est avec lui.
- Un calque très proche s'efface, puis disparaît une fois derrière la caméra. Un plan qui traverse la caméra est coupé.
- **Jamais de bord de décor** : un calque qui remplit l'image au repos est agrandi juste assez, pour toute la scène, pour
  que la caméra n'en montre pas le bord. Un rectangle uni qui touche un bord est prolongé de ce côté.
- Mise au point : flou selon l'écart entre la distance du calque et celle du calque net. Passage d'un calque net à
  l'autre en 0,6 s. Sans calque choisi, l'image (profondeur 0) est nette.
- Le flou de vitesse d'un calque tient compte du mouvement de la caméra, comme dans After Effects.
- Le fond de scène, les sous-titres et le grain ne bougent pas.

## Étager

Quand une caméra arrive sur une scène toute plate, les calques prennent des profondeurs selon leur ordre : le décor
loin, le premier plan proche. Un texte posé sur sa boîte reste avec elle. Un bouton « Étager les calques » le refait.
Les bandeaux de nom et le logo d'angle restent fixes.

## Écran

- **Timeline** : une ligne « Caméra » tout en haut, avec les images clés. Un clic la choisit. Tirer une image clé d'un
  mouvement prêt le rend « Libre ». Les calques nets sont marqués d'un petit rond.
- **Panneau « Caméra »** : grille des 8 mouvements, Force, Sens, Allure, Tremblement ; réglages de la pose en mode
  Libre ; « Mise au point » avec la suite des calques nets ; « Vue de dessus » où l'on tire les calques en profondeur ;
  « Étager les calques » ; « Retirer la caméra ».
- **Sur l'image**, caméra choisie : on la déplace à la souris (Glisser, Tourner, Avancer ; touche C pour changer
  d'outil, comme dans After Effects), la molette avance.
- **Calque** : « Profondeur » dans Position, et « Fixe devant la caméra ».
- **Bibliothèque**, onglet Animer : un volet « Caméra » avec les mouvements, à glisser sur l'image ou à cliquer.
- **Réglages de la scène** : la même grille, pour ajouter une caméra.

## Photo en profondeur

Effet pour les photos : le logiciel sépare le sujet, rebouche le fond, et pose deux calques à deux profondeurs, avec un
mouvement de caméra s'il n'y en a pas. Le fond rebouché est une nouvelle image enregistrée avec le projet. « Titre
derrière le sujet » fait la même chose et glisse un titre entre les deux. Sans sujet trouvé, on le dit et rien ne change.

## Modèles

Événement, Journal du campus, Histoire et Diplômés reçoivent profondeur, caméra et mise au point. Deux nouveaux modèles
dans la famille Zurcher, venus de la maquette : « Tournoi » (photo en profondeur) et « Campus en vol » (vol entre des
photos). Les projets déjà enregistrés ne changent pas.

## Limites dites

Les calques restent des images plates dans l'espace. Le fond rebouché est deviné. Le flou d'un calque très incliné est
le même partout. Pas de lumières 3D, pas de plusieurs caméras, pas de profondeur animée calque par calque.
