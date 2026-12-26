# La traversée de photos

Accord donné dans la conversation (« Construire les deux »), avec une vidéo de référence : la caméra avance dans un nuage
de photos et de vidéos, jusqu'à une grande image où l'année passe de 2026 à 2027.

## Ce que ça doit donner

- Les cartes, aux coins arrondis et de tailles variées, grossissent, deviennent floues tout près, puis sortent de l'image.
- À la fin, il reste la grande image de fond et l'année, dont le dernier chiffre tourne.
- On dépose toutes ses photos et vidéos d'un coup : elles se placent seules, les exemples du modèle s'en vont.
- Chaque carte reste un calque ordinaire : on la tire, on la remplace, on change le moment où la caméra l'atteint.

Hors sujet : caméra libre en 3D, trajet courbe, tri par date ou par visage.

## Approches

1. **Des images-clés de taille et de place sur chaque carte.** Rien à ajouter au moteur, mais une carte ne se déplace plus à la
   souris, et changer la durée demande de tout recalculer.
2. **Une vraie scène 3D.** Libre, mais difficile à manipuler et étrangère au reste du logiciel.
3. **Une avancée par scène, une profondeur par calque (retenue).** Une carte garde sa place et sa taille « quand la caméra
   l'atteint » ; le reste se déduit de l'instant. Une valeur à régler, et tout le logiciel continue de marcher.

## Comment

- `Scene.travel` : chemin de la caméra, compté en distances de regard. 0 = immobile, comme avant.
- `Layer.depth` : part du chemin (0 à 1) où la caméra atteint le calque. Absente : le calque ne bouge pas.
  Distance = 1 + chemin × (profondeur − avancée) ; grossissement = 1 / distance, autour du centre de l'image.
- L'avancée ralentit vers la fin et s'arrête aux 88 % de la scène, pour laisser lire l'année.
- Tout près (distance sous 0,6), le calque devient flou ; sous 0,22 il s'efface ; à 0,12 il n'est plus dessiné.
- Entre eux, les calques en profondeur sont dessinés du plus loin au plus proche, quel que soit leur ordre dans la liste.
- Un calque qui suit un objet d'une carte prend la profondeur de cette carte.
- Placement : une direction par carte, à l'angle d'or ; jamais sur le centre, où se lit l'année. Une carte qui l'évite à sa
  vraie taille l'évite toujours. Plus il y a de photos, plus le chemin est long, jusqu'à une limite.
- Les vidéos posées en nuage tournent en boucle, sans leur son.
- `TextProps.next` : le texte devient un autre texte ; les lettres qui changent tournent comme un compteur.
- Modèle « Rétrospective » : 15 photos, l'année, une police à empattements épais (Zilla Slab, licence OFL).
