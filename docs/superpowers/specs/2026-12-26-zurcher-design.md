# Modèles Zurcher, bandeaux de nom et intros de logo

Accord donné dans la conversation (« Construire avec bleu zurcher ») sur trois planches de maquettes. L'utilisateur trouvait la
famille « Université Zurcher » trop « fait par IA » et a montré sept vidéos comme point de départ : titres rythmés, génériques
d'information, archives, bandeaux de nom, logos animés.

## Ce que ça doit donner

- **Six modèles** à la place des sept anciens : Inscriptions, Événement, Journal du campus, Histoire, Diplômés, Pensée de la
  semaine. Bleu Zurcher `#2246D2`, noir `#141416`, blanc cassé `#ECE7E2`, grain, photos en noir et blanc ou en deux tons. Pas de
  dégradés dorés, ni de boutons ronds, ni de halos. « Affiches Zurcher » reste ; les projets déjà enregistrés ne changent pas.
- **Six bandeaux de nom** : on en glisse un sur sa vidéo, on écrit le nom et la fonction, il entre et sort tout seul.
- **Quatre intros de logo** : En relief, Dessiné, Cinéma, Rapide. Elles s'ouvrent avec le logo de l'université ; on le remplace par
  n'importe quel logo, une seule fois pour toute l'intro.
- **La couleur d'un modèle entier en un clic.**

Hors sujet : musique, logo vectoriel, kit de marque, recherche de modèles, caméra 3D libre. Les vidéos de référence n'ont été
vues qu'en images fixes : les mouvements sont une interprétation. Rien n'en est copié.

## Approches

**Bandeaux de nom**
1. *Plusieurs calques posés ensemble* (fond, nom, fonction). Aucun ajout au moteur, mais il faudrait les déplacer, les allonger et
   les couper tous à la fois : il n'y a pas de groupes de calques.
2. *Une image animée toute faite.* Impossible à corriger.
3. *Un seul calque « bandeau » (retenu).* Il se déplace, s'étire dans le temps et se copie comme n'importe quel calque ; le cadre
   suit la longueur du nom.

**Logo en relief et logo dessiné**
1. *Images préparées pour le logo de l'université.* Beau, mais inutilisable avec un autre logo.
2. *Vraie 3D à partir d'un logo vectoriel.* Il faudrait demander un fichier que peu de gens ont.
3. *Relief et traits calculés à partir de l'image (retenu).* Marche avec n'importe quel PNG ou JPG.

**Matières (mur, plâtre, hachures)**
1. *Images fournies.* Il faudrait les trouver libres de droits, et elles alourdissent le logiciel.
2. *Calculées une fois, puis gardées en mémoire (retenu).* Rien à télécharger, et leur couleur se change.

**Mots découpés et répétés** : un calque par copie obligerait à écrire le mot trois fois. Retenu : une option du texte, écrit une
seule fois.

## Comment

- `Kind::Banner(BannerProps)` : `style` (`Bar`, `Boxes`, `Emblem`, `Line`, `Squares`, `Live`), `name`, `role`, `tag`, police et
  taille du nom, `paper`, `ink`, `logo`, `right`, `fit`, `draw_in`, `draw_out`. La couleur principale est celle du calque.
  L'origine est le bord gauche, au milieu : un nom plus long s'étend vers la droite (l'inverse si `right`). Posé, il dure 5 s.
- `ImageProps::relief` : `Relief { height, light, angle, dim, gloss }`, et l'épaisseur est celle du calque (`extrude`). Les pentes viennent du contour et des
  couleurs de l'image ; l'angle de la lumière s'anime ; l'épaisseur se voit quand l'image pivote. L'effet « Relief 3D » accepte
  les photos.
- « Tracé » sur une photo : ses contours se dessinent au crayon, puis elle apparaît. Sur une photo « Coup de pinceau »
  (`MountStyle::Brush`), il la peint.
- `TextProps::echo` : `Echo { count, cut }`, copies du mot au-dessus, coupées de plus en plus haut.
- Décors : Hachures, Points, Losanges, Mur usé, Plâtre. Forme : Gribouillis.
- `Project::tint(to)` : la couleur principale change, et ses teintes voisines (photos en deux tons, ombres) tournent avec
  elle. Pastilles « Couleur du modèle » dans les réglages de la scène.
- Remplacer une image détourée la remplace partout où elle est montrée. Un logo sur fond uni perd ce fond, sans trouer l'intérieur.
- Un logo garde la place de l'ancien : le même carré, un peu plus large s'il est tout en longueur ; dans un gros plan, la même surface.
- Sur un décor sombre, les parties noires d'un logo passent en blanc (`ImageProps::light`) ; « Logo en clair » les remet. Un médaillon
  sombre à lettres claires et une photo ne changent pas.
- `FORMAT_VERSION` passe à 13.
