# Stabiliser une vidéo — conception

Demande : « ajouter un outil de stabilisation vidéo aussi ».

## Ce que voit la personne

- Effet « Stabiliser », à glisser sur une vidéo (onglet Effets), ou un interrupteur dans ses réglages.
- Le mouvement de la caméra est étudié une fois, en tâche de fond ; la vidéo se redresse dès que c'est prêt. Changer un
  réglage ne refait pas l'étude.
- « Mouvement doux » : la caméra avance, tourne et suit comme avant, sans trembler. « Plan fixe » : comme sur un trépied ;
  si la caméra bouge trop pour cela, on le dit et le mouvement est seulement adouci.
- « Force », de 0 à 100 %. L'image est agrandie juste ce qu'il faut pour ne jamais montrer de bord vide, et l'on dit de
  combien.
- Marche avec tout le reste : fond supprimé, pinceau, objet suivi, garder au centre, ralenti, cadres.

## Approches

- Déplacer et tourner le calque : simple, mais il faut l'agrandir soi-même, et la perspective tremble encore aux bords.
- Fabriquer une copie stabilisée du fichier : lourd, un second passage de compression, et tout refaire à chaque réglage.
- **Retenue : redresser l'image au moment où on la dessine.** Une seule lecture de l'original, aucune perte de plus, les
  autres outils continuent de travailler dans l'image d'origine.

## Construction

- **Mouvement de la caméra** (`video/sway.rs`) : chaque image du fichier est superposée, en petit, à une image de référence
  proche (l'aligneur de « Effacer au pinceau »). On garde de quoi passer d'une image à la suivante : déplacement,
  rotation, taille, et ce que la perspective en dit. Travail par blocs fixes, pour que le résultat ne dépende pas de
  l'ordre des demandes ; rangé sur le disque comme les autres calculs. Un changement de plan coupe le chemin.
- Une vidéo coupée en morceaux qui se suivent garde un seul chemin et un seul agrandissement : rien ne saute à la coupure.
- **Chemin calme** (`steady.rs`) : pour chaque image, la caméra voulue est la moyenne, en cloche, de la place qu'elle avait
  juste avant et juste après, en suivant la tendance aux deux bouts. Là où il faudrait trop agrandir, le lissage se
  resserre, sans à-coup.
- **Perspective** : une caméra qu'on tient tourne plus qu'elle ne se déplace. Le rapport entre les deux se mesure sur le
  clip, et la correction en tient compte : les bords ne respirent pas.
- **Dessin** : la correction s'ajoute au calcul qui va chercher chaque pixel. Sans stabilisation, rien ne change.
- Un point suivi, ou montré d'un clic, passe par la même correction dans un sens ou dans l'autre.
- Ralenti fondu : la seconde image est remise à la place de la première avant le mélange.
- L'export attend la fin de l'étude. Une vidéo encore à l'étude se montre telle quelle dans l'aperçu.

## Non prévu

Déformation par zones, correction de l'obturateur roulant, bords inventés, stabiliser une photo.

Réglage `steady: Option<Steady { force, still }>` sur l'image. Format de projet 19.
