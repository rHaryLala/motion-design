# Supprimer le fond — conception

Approuvée dans la conversation (« Avec le pinceau »).

**Pourquoi :** poser une personne, un animal ou un objet à soi dans les modèles, et se filmer devant ses titres.

## Ce que voit la personne

- Réglages d'une photo ou d'une vidéo : « Fond » avec Garder, Supprimer, Couleur unie. L'original n'est jamais
  touché : « Garder » le remet. « Supprimer le fond » se glisse aussi depuis Effets.
- **Supprimer** : la découpe se calcule en tâche de fond, l'image reste visible en attendant. Photo : personnes,
  animaux, objets. Vidéo : personnes, avec un pourcentage d'avancement ; la partie déjà faite se voit tout de suite.
- **Couleur unie** : la couleur du fond est trouvée toute seule ; une pipette permet d'en cliquer une autre dans
  l'image. « Tolérance » élargit la gamme retirée.
- **Bord** : plus serré ou plus large.
- **Retoucher au pinceau** (photo) : une grande fenêtre montre la photo ; ce qui est retiré reste visible en
  transparence. Garder ou Effacer, taille du pinceau, zoom à la molette, annuler, tout recommencer.
- Papier découpé, ombre et lueur suivent la découpe.
- L'export attend que tout soit détouré et le dit.

## Non prévu

Pinceau sur une vidéo, animaux et objets en vidéo, séparation de plusieurs sujets, remplacement du fond par IA.

## Approches

1. Tout automatique — un clic, un réglage du bord.
2. **Avec un pinceau en plus** — retenue par la personne : corrige les erreurs de l'automatique sur une photo.

## Choix de construction

- Deux réseaux livrés dans le logiciel : BiRefNet-lite (MIT) pour les photos, MODNet (Apache 2.0) pour les
  personnes en vidéo. Moteur `rten`, en Rust pur : toujours un seul `.exe`, sans rien à installer.
- BiRefNet est réécrit par `tools/modeles.py` pour le même résultat avec 7 fois moins de mémoire (7,8 Go → 1,1 Go) :
  convolutions déformables calculées une position à la fois, empilements remplacés par des sommes. Les poids sont
  gardés sur 8 bits : 45 Mo en tout au lieu de 230.
- Une découpe est un masque réduit (1024 × 1024 pour une photo, environ 0,3 million de points pour une vidéo),
  affiné à la taille affichée en suivant les contours de l'image. La couleur de l'ancien fond est retirée du bord.
- Le masque d'une photo est rangé dans le projet ; ceux d'une vidéo dans le même dossier que sa copie légère,
  recalculés s'ils manquent. Seules les images montrées par le projet sont calculées.
- Les coups de pinceau sont gardés comme des traits, en proportion de la photo : annulables, légers, nets en 4K.
- Une seule découpe de photo à la fois, pour la mémoire. Le réseau est libéré ensuite.
- Format de projet 6.
