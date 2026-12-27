# Une seule timeline, une vidéo comme son, des outils pour la voix

**Demande.** « Je ne veux pas qu'on mette par scène comme ceci mais un seul timeline pour l'entièreté du projet comme dans les autres logiciels de montage, et pour le son, faites qu'on puisse avoir un outil d'amélioration de voix, de réduction de bruit etc., utilise ffmpeg et tu peux prendre les modèles spécialisés dans ceux-là, faites aussi qu'on puisse prendre une vidéo comme son mais on va prendre seulement le son et on enlève sa vidéo si on la veut placer dans la timeline de l'audio. »

**Pourquoi.** Dans Premiere Pro ou CapCut, on voit tout le film d'un coup et on pousse les blocs où l'on veut. Ici, il fallait passer de scène en scène : on ne voyait jamais que la timeline d'une seule.

## 1. Une seule timeline

### Ce que voit l'utilisateur

- La bande de cartes du haut disparaît. Une seule règle va du début à la fin de la vidéo.
- Des **pistes partagées** (V1, V2, V3…) : deux blocs qui ne se chevauchent pas tiennent sur la même ligne. La piste du haut passe devant.
- Tout en bas des pistes, la piste **Fond** : un morceau par fond, bout à bout, avec sa petite image, et la pastille de transition entre deux morceaux. On tire son bord pour l'allonger, on le glisse pour changer l'ordre.
- Au-dessus, les sous-titres et la caméra ; en dessous, les sons (A1, A2…). Tout se lit sur la même règle.
- Un bloc se glisse n'importe où, sur n'importe quelle piste, d'un bout à l'autre du film. Posé à cheval sur deux fonds, il passe au-dessus de tout : un logo ou un titre peut rester à l'écran pendant toute la vidéo.
- Tirer un bloc au-delà de la fin allonge la vidéo.
- L'en-tête d'une piste montre le nom du bloc qui passe à la tête de lecture ; son œil et son cadenas valent pour toute la piste.

### Approches

1. Tout fondre en une seule scène géante. Impossible sans abîmer les modèles : chaque fond a sa caméra, son zoom et sa transition.
2. Montrer les scènes l'une après l'autre, mais garder leurs murs. Le bloc s'arrêterait contre un mur invisible.
3. **Retenue : les scènes restent rangées dans le fichier, la timeline n'en montre plus qu'une seule bande, et des calques peuvent appartenir au film entier.**

### Règles

- La place d'un bloc se déduit de l'ordre d'affichage : un bloc est toujours au-dessus de ceux qu'il recouvre à l'écran. Une piste choisie à la main est retenue.
- Déposé sur un bloc, un autre se met juste au-dessus. Déposé sous V1, il passe derrière tout.
- Un bloc qui a d'autres blocs devant lui ne peut pas déborder de son fond : il les cacherait. Il s'arrête au bord.
- Un calque accroché à un objet s'en détache s'il change de fond.
- Une transition reste sur sa coupe.
- Projet en version 17 ; les anciens s'ouvrent comme avant et donnent les mêmes images.

## 2. Une vidéo comme son

- Lâchée sur la partie son, ou choisie avec « Ajouter une musique ou un son », une vidéo devient un son : son image n'est pas gardée. Seule sa bande son est rangée dans le projet.
- Clic droit sur une vidéo : « Séparer le son » (il descend dans la partie son, calé, et la vidéo devient muette) et « Garder seulement le son ».

## 3. Des outils pour la voix

- Sur un son comme sur une vidéo, une partie **Voix** avec un bouton « Améliorer la voix » qui règle tout d'un coup, et chaque réglage à part : bruit de fond, écho, clarté, sifflantes, volume égal.
- « Écouter avant / après » sur le même passage.
- Le calcul se fait en tâche de fond ; en attendant, on entend l'original. L'export l'attend.
- ffmpeg pèse de 30 à 130 Mo par système et se livre comme un second programme à signer. Les mêmes traitements (réduction du bruit, passe-haut, égaliseur, dé-esseur, compresseur, niveau, limiteur) sont écrits dans le logiciel, sans rien ajouter à installer.
- Le fichier d'origine n'est jamais changé : on peut toujours revenir en arrière.

## Hors sujet

Enregistrement au micro, égaliseur à bandes, plusieurs timelines, déplacement automatique de toute la suite quand on supprime un bloc.
