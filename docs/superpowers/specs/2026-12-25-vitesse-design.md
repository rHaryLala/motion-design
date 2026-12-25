# Ralenti et accéléré — conception

Approuvée dans la conversation (« Construire comme ça »).

**Pourquoi :** appuyer un geste ou passer vite sur un moment long, dans un Reel.

## Ce que voit la personne

- Réglages d'une vidéo, ligne « Vitesse » : boutons ¼×, ½×, 1×, 2×, 4× ; curseur de 0,1× à 10× ; dessous,
  « 3,0 s de vidéo → 6,0 s à l'écran ».
- « Ralenti » (0,5×) et « Accéléré » (2×) dans l'onglet Effets, à glisser sur une vidéo ou à cliquer.
- Le passage choisi ne change pas : sa barre s'allonge ou se raccourcit. La scène ne change pas toute seule ;
  « Adapter la scène à la vidéo » la règle.
- « S » coupe le clip en deux, chaque morceau a sa vitesse. Les morceaux suivants du même clip, collés à celui
  qu'on règle, restent collés.
- Le son suit la vitesse sans changer la hauteur des voix.
- « Adoucir », activé au départ, fond les images entre elles quand un ralenti en manque. Une vidéo filmée à
  120 ou 240 images par seconde reste nette à l'export.

## Non prévu

Vitesse variable dans un clip, lecture à l'envers, images créées par IA.

## Approches

1. **Une vitesse par clip** — retenue : simple à comprendre, et découper permet déjà de varier.
2. Vitesse variable (courbes) — plus spectaculaire, plus à apprendre ; possible ensuite sans rien refaire.

Pour le son : le ré-échantillonner change la voix ; un vocodeur de phase est lourd et flou sur la parole ;
retenu, un recollage de grains de 40 ms alignés sur l'onde (WSOLA). Seule la position des grains est calculée
d'avance, le son se lit ensuite n'importe où.

## Choix de construction

- `Take.speed` (0,1 à 10, défaut 1) et `Take.smooth` (défaut oui). `from` et `skip` restent en secondes du fichier.
  Format de projet 4.
- Une barre fait au moins 0,1 s : la vitesse s'arrête là plutôt que de changer le passage.
- La partie arrêtée sur la dernière image garde sa durée. En boucle, la barre ne change pas.
- « Adoucir » agit sous 24 images par seconde affichées. L'aperçu, dont la copie légère a 30 images par seconde,
  peut donc fondre des images que l'export montrera nettes.
- Dans un enregistrement d'écran, une image reste longtemps quand rien ne bouge : le fondu se fait juste avant
  la suivante, pas pendant toute l'attente.
- À vitesse 1, image et son passent par le chemin actuel, inchangé.
