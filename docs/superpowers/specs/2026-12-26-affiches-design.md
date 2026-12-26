# Affiches animées

Accord donné dans la conversation (« Construire les affiches »), avec une vidéo de référence : des affiches verticales d'une à
deux secondes s'enchaînent pendant qu'une voix parle, et chaque mot apparaît quand il est dit.

## Ce que ça doit donner

- Six affiches : fond papier ou noir, grand rond de couleur, mot géant derrière le sujet, petits traits et codes-barres qui se
  dessinent.
- La photo qu'on met à la place d'un exemple est détourée et passée en noir et blanc toute seule.
- La couleur se choisit une fois et change partout. Une version aux couleurs de Zurcher, bleu et or, avec le logo.
- La voix : on importe l'enregistrement, on écrit la phrase, on appuie sur une touche à chaque mot pendant l'écoute. Chaque mot
  apparaît à ce moment-là, et les affiches changent avec la phrase.
- Deux passages : glissé flou, et rond qui grandit jusqu'à remplir l'image.

Hors sujet : images inventées, texte écrit à partir de la voix, sous-titres, enregistrement au micro.

## Approches

1. **Un calque par mot, chacun avec son départ.** Rien à ajouter au moteur, mais corriger la phrase devient pénible : il faut
   replacer chaque mot à la main.
2. **Garder l'animation « par mots » et régler sa cascade.** Simple, mais régulière : une voix ne l'est pas.
3. **Une liste d'instants sur le texte, un par mot (retenue).** Le texte reste un seul calque, on l'écrit normalement, et
   l'entrée choisie (flou, glissement…) joue pour chaque mot à son instant.

## Comment

- `TextProps.spoken` : l'instant de chaque mot, en secondes depuis le début du calque. Vide : comme avant. Un mot en trop arrive
  un peu après le dernier. L'entrée du calque donne la façon d'arriver et la durée d'un mot ; son moment fort tombe sur l'instant.
- `TextProps.punch` : la dernière ligne plus grande et plus grasse.
- La phrase d'une scène est son texte aux mots minutés. Une ligne écrite dans la fenêtre « Ma voix » = une scène : des scènes sont
  copiées s'il en manque, retirées s'il y en a trop, juste avant la dernière (celle du logo), et tout s'annule d'un coup.
- Calage : une scène commence 0,2 s avant son premier mot ; le passage raccourcit si la voix enchaîne vite ; le silence du début
  de l'enregistrement est sauté ; la dernière affiche reste 1,5 s après son dernier mot. L'appui est avancé de 0,08 s, le temps
  de la main. Sans enregistrement, on peut taper le rythme en silence.
- Corriger un mot : son repère se tire sur la barre du calque.
- Quatre formes « Détails d'affiche » : code-barres, cercle pointillé, coins, cadre à poignées. « Tracé » les dessine.
- Deux transitions : « Glissé flou » (les deux affiches glissent ensemble, étirées, l'une s'efface dans l'autre) et « Rond » (le
  plus grand rond de la scène grandit, puis laisse voir la suivante).
- `replace_color` change aussi les versions translucides de la couleur. Les couleurs de Zurcher sont proposées dans le choix.
- Une photo opaque posée à la place d'un exemple détouré est détourée elle aussi.
- Deux modèles, construits par le même code : « Affiches animées » et « Affiches Zurcher ».
