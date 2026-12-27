# Garder au centre, et effacer — conception

Demande : « cadrer automatiquement un sujet pour qu'il soit toujours au milieu de l'écran », et « il y a une ombre d'un
drone sur ma vidéo et je veux que l'ombre disparaisse […] on prend les pixels qui sont autour, comme ça il n'y a pas trop
de différence entre le masque et les sujets aux alentours ».

## 1. Garder au centre

### Ce que voit la personne

- Effet « Garder au centre », à glisser sur une vidéo ou une photo (onglet Effets), ou un interrupteur dans ses réglages.
- Aussitôt posé, les personnes sont trouvées toutes seules et restent au milieu. « Choisir un autre sujet… » : un clic sur
  n'importe quoi dans l'image, et c'est cela qui reste au milieu.
- « Zoom » et « Douceur » se règlent ; sans y toucher, le zoom est juste ce qu'il faut pour que le sujet arrive au milieu.
- Marche dans les trois formats : une vidéo large posée en 9:16 suit la personne au lieu de couper l'image au milieu.
- Une vidéo dans un cadre (polaroid, vignette) garde son cadre : c'est l'image dedans qui se recadre.
- Jamais de bord vide : si le sujet touche le bord de la vidéo, il s'écarte du milieu plutôt que de montrer du noir.

### Construction

- Réglage sur l'image : `center: Option<Center { marks, zoom, calm }>`. Sans point posé, les personnes ; avec, l'objet
  montré, suivi comme par « Suivre un objet » (mêmes trajets, mêmes corrections, même attente avant l'export).
- Personnes : le réseau du détourage, sur 5 images par seconde seulement ; le milieu de ce qu'il trouve, entre les deux.
- Le mouvement est lissé dans le temps (courbe en cloche), et le zoom est le même pour toute la durée du clip : il ne pompe
  pas.
- Fenêtre montrée : l'écran si le calque le couvre, sinon le calque. À l'instant du rendu, le calque devient cette fenêtre,
  et l'on calcule la partie de l'image qui s'y montre. Tout le reste (ombre, cadre, effets, caméra) ne voit pas la
  différence.

## 2. Effacer

### Ce que voit la personne

- Effet « Effacer un objet ou une ombre », à glisser, ou bouton « Effacer au pinceau… » dans les réglages.
- La fenêtre du pinceau, déjà connue : on s'arrête sur une image, on peint sur l'ombre, c'est tout. La zone suit l'ombre
  dans les autres images, et le résultat se montre dès qu'il est calculé.
- Un second pinceau, « Protéger », rend ce qu'on a couvert de trop.
- Chaque trait a sa barre sous la bande de la vidéo, comme pour la découpe.
- Marche sur une photo.

### Construction

- Réglage sur l'image : `wipe: Option<Wipe { touches, still, kind }>`. Les traits sont ceux du pinceau, avec le même
  enregistrement. `still` : la zone reste au même endroit de l'écran (un logo, une date). `kind` : laisser choisir, ou
  dire soi-même « ombre » ou « objet ».
- **La zone** suit ce qui est peint par sa forme et son contraste avec le tour, pas par le dessin du sol : une ombre de
  drone glisse sur un sol qui défile. Un trait trop large se resserre : ce qui bouge avec le décor n'est pas la tache.
- **Une ombre est éclairée, pas remplacée.** On compare chaque point du sol dans l'ombre et hors de l'ombre, on en tire
  ce que l'ombre enlève (une valeur par couleur, un bord flou), et l'on rend cette lumière. Le vrai sol reste donc
  dessous, net et sans invention.
- **Un objet est rempli**, dans cet ordre : le vrai décor vu dans une image où la zone n'était pas dessus, remis en place
  d'après le mouvement de la caméra ; sinon, un morceau inventé une seule fois à partir du tour, puis accroché au décor. Un
  même point du sol a toujours la même source : rien ne scintille.
- **Ombre ou objet ?** Une ombre laisse voir le sol au travers, partout pareil. Deux mesures le disent, et l'on ne peint
  rien de plus.
- Lumière raccordée au tour, bord fondu ; ce qui est protégé garde un bord net et ne sert jamais de source.
- Calculé en tâche de fond par passages de 7 s, une pièce par image, gardée sur le disque comme les détourages (même
  dossier, même ménage) ; l'aperçu et l'export posent la même pièce. L'export attend la fin.

## Non prévu

Enlever l'ombre d'une personne qui reste, remplacer un objet par un autre, reconstruire un visage.

Format de projet 16.
