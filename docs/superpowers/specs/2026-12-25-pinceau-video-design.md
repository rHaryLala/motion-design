# Pinceau sur les vidéos — conception

Approuvée dans la conversation (« Construire comme ça »).

**Pourquoi :** finir proprement la découpe d'une vidéo — enlever un reste de décor, récupérer une main ou un objet
effacé par erreur — sans repeindre 30 images par seconde.

## Ce que voit la personne

- « Retoucher au pinceau… » apparaît aussi pour une vidéo, avec « Supprimer » comme avec « Couleur unie ».
- La même fenêtre que pour une photo, avec dessous la bande de la vidéo : lecture, tête de lecture à glisser,
  image par image avec les flèches.
- On s'arrête sur une image, on peint. Le trait suit ce qui a été peint, avant et après.
- Chaque trait a sa barre sous la bande : elle montre quand il agit. Ses bords se tirent pour raccourcir ou allonger ;
  il se supprime seul.
- Quand ce qui était peint n'est plus reconnaissable, le trait s'arrête là. Tirer le bord plus loin le force à continuer.
- Le suivi se prépare en tâche de fond ; on peut peindre tout de suite, la barre s'allonge à mesure.
- Annuler, rétablir, tout recommencer comme pour une photo. Toute la retouche compte pour une étape hors de la fenêtre.
- L'aperçu, les ralentis, les vitesses variables et l'export montrent les mêmes corrections. L'export attend la fin du suivi.

## Non prévu

Détourer un animal ou un objet du début à la fin par quelques traits, retrouver un sujet après une coupure ou un passage
devant lui, trait à main levée déformable, suivi d'un calque par un autre.

## Approches

1. **Le trait suit ce qui est peint** — retenue. Mesuré sur un clip difficile (tête qui bouge vite), moyenne de cinq
   départs : 95 % juste après une demi-seconde, 90 % après 1 s, 80 % après 2 s ; corps entier, 90 % après 2 s.
2. Le trait reste au même endroit : deux fois moins juste dès que ça bouge.
3. Repeindre chaque image : précis, mais trop long.

## Choix de construction

- **Le mouvement est calculé une fois par vidéo, pas par trait.** Entre deux images voisines, une petite carte dit d'où
  vient chaque point. Suivre un trait, c'est enchaîner ces cartes : immédiat, donc un nouveau trait suit aussitôt.
- Images analysées : 30 par seconde au plus, 192 points de côté (384 est quatre fois plus lent et pas plus juste), cartes
  de 64 cases de côté. Une carte plus fine
  n'apporte que 1 à 2 % après 2 s. Recaler sur l'image peinte n'apporte rien de sûr : pas fait.
- Entre deux images analysées (ralenti, 60 images par seconde), la position est mélangée.
- **Perte :** écart moyen entre l'image et l'image peinte, sous le trait, rapporté au contraste. Mesuré avec de vrais
  masques : à 0,1 le trait est juste à 93-95 %, à 0,3 à 83-87 %, à 0,6 à 69 %. Il s'arrête à 0,6 pendant trois images, ou
  dès que l'image entière change d'un coup (les coupures donnent plus de 0,9 ; un mouvement, moins de 0,4), ou quand ce
  qui était peint est sorti de l'image.
- **Ce qui se découvre derrière un objet n'est pas repeint :** chaque point est suivi à l'aller et au retour ; s'il ne
  retombe pas à sa place, ou ne ressemble plus, il n'est pas couvert. Un point est couvert franchement ou pas du tout, le
  bord seul est doux. Un petit trou (4 cases, 6 % de la largeur) entouré par le trait est comblé, sauf si la personne
  l'avait laissé vide.
- Le trait est gardé tel que peint (net en 4K), avec l'instant du fichier où il l'a été et ses deux bornes : absentes tant
  que la personne n'y a pas touché. Couper ou déplacer un clip ne change donc rien aux retouches.
- Les cartes sont rangées comme les masques, à côté de la copie légère, et recalculées si elles manquent.
- Format de projet 7.
