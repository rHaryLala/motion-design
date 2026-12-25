# Caler sur le rythme : conception

Validée par l'utilisateur le 25 décembre 2026 (« Temps le plus proche »).

## Intention

Que les changements de scène et les animations tombent sur les temps de la musique, sans réglage à la main. Usage visé : Reels et intros, où chaque coupe doit « taper » avec la musique.

## Objectifs

- À l'import d'une musique, trouver son tempo et marquer les temps sur l'onde.
- Un bouton « Caler sur le rythme » : les changements de scène et l'arrivée des calques vont sur le temps le plus proche ; pulsations et clignotements prennent le tempo.
- Une scène n'est jamais raccourcie au point de couper une animation d'entrée.
- Ctrl+Z annule tout d'un coup.
- En glissant une scène, un calque ou un son, l'aimant accroche les temps ; Maj le libère.
- Tempo corrigeable : doubler, diviser par deux, taper en rythme.
- Sans rythme net : le dire et ne rien changer.

## Hors périmètre

Montage à cadence fixe, tempo très changeant, choix automatique des effets selon la musique, recalage permanent après le clic.

## Ce qui serait un échec

- Des repères à côté des temps qu'on entend.
- Un texte qu'on n'a plus le temps de lire.
- Un calage qui change le contenu, l'ordre ou les effets.

## Contraintes

- 100 % hors ligne, sans ralentir l'import de façon gênante.
- Une transition se termine à l'instant où la scène suivante commence : c'est cet instant qui se cale.
- Les anciens projets s'ouvrent toujours, et reçoivent leurs repères.

## Approches envisagées

- **Durée des scènes.** Temps le plus proche (montage presque inchangé, lecture des textes respectée) ou cadence fixe (plus nerveux, plus uniforme). Choix de l'utilisateur : temps le plus proche.
- **Analyse.** Une bibliothèque de détection (souvent liée à du C ou sous licence GPL) ou une analyse maison. Retenu : maison, car seuls un tempo et une phase sont nécessaires.
- **Repères.** Suivre chaque attaque (irrégulier) ou poser une grille de tempo régulière. Retenu : la grille, qui reste juste dans les passages calmes.

## Laissé au constructeur

Méthode d'analyse, seuil du « rythme net », dessin des repères, textes de l'interface.
