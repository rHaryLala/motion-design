# Vitesse variable — conception

Approuvée dans la conversation (« Construire comme ça »).

**Pourquoi :** donner de l'impact à un geste ou à une révélation dans un Reel.

## Ce que voit la personne

- Réglages d'une vidéo, sous « Vitesse » : « Mouvement », avec Aucun, Ralenti sur l'action, Départ lent,
  Arrivée lente, À-coups. Chaque choix montre sa courbe. Les quatre mouvements se glissent aussi depuis Effets.
- Dessous, les images du passage, la courbe de vitesse, et un repère « action » à tirer jusqu'au moment à
  montrer au ralenti. L'image affichée suit le geste.
- « Force » : d'un léger freinage à un arrêt presque complet.
- Le passage reste le même, sa barre s'ajuste ; « Adapter la scène à la vidéo » règle la scène.
- Les boutons de vitesse accélèrent ou ralentissent l'ensemble.
- Le son suit chaque changement sans changer la hauteur de la voix.
- Couper avec S ne déplace rien.

## Non prévu

Courbe libre, lecture à l'envers, calage automatique de l'action sur la musique.

## Approches

1. **Mouvements tout prêts** — retenue : un clic, un repère, un curseur.
2. Courbe libre à points — plus précis, plus long à apprendre ; possible ensuite, la lecture passe déjà par
   une courbe quelconque.

## Choix de construction

- Le mouvement est attaché à la vidéo, pas à la barre : `at` est un instant du fichier. Rogner et couper ne
  déplacent donc aucune image. Choisir un autre passage emmène le mouvement avec lui.
- La courbe est une suite de nœuds (instant du fichier, lenteur) ; entre deux nœuds la lenteur varie en ligne
  droite, ce qui se calcule exactement dans les deux sens : fichier → écran et écran → fichier.
- Force 0 à 1 : lent de 0,7× à 0,1×, rapide de 1,3× à 3×, multipliés par la vitesse du clip.
- Au départ, l'action est l'image affichée si elle est dans le passage, sinon son milieu.
- « Adoucir » agit selon la vitesse du moment : les parties rapides restent nettes.
- Format de projet 5.
