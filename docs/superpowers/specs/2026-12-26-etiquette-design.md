# L'étiquette qui suit un objet — conception

Approuvée dans la conversation (« Construire les deux ») d'après une vidéo donnée en exemple : un titre sur un bandeau
jaune, un trait blanc, et un point qui reste collé à une voiture filmée du ciel.

**Pourquoi :** nommer ce qu'on voit dans une vidéo (une personne, un bâtiment, un objet) sans animer à la main.

## Ce que voit la personne

- Un élément **« Étiquette »** à glisser. On le lâche *sur l'objet* : le point se pose là, le titre se place à côté, et le
  suivi démarre tout seul. L'étiquette se dessine : le point, le trait, le bandeau, les textes ; puis se retire à la fin.
- Le point se tire à la souris. Le poser ailleurs, à n'importe quel instant, **corrige** le suivi à partir de là ; les
  corrections précédentes restent. Le titre se tire à part ; il suit le point, ou reste en place si on le demande.
- **Tout autre calque** (texte, photo, logo, forme) a un bouton « Suivre un objet » : on clique sur l'objet dans la vidéo,
  et le calque garde sa place par rapport à lui. Option : il grandit avec l'objet.
- Pendant le calcul, le pourcentage s'affiche et l'aperçu reste utilisable. L'export attend la fin.
- Si l'objet se cache, le calque s'efface en douceur, puis revient si l'objet reparaît vite au même endroit. Sinon la barre
  du calque montre où il est perdu, et un bouton y mène pour replacer le point.
- Sur une photo, l'étiquette s'accroche aussi : elle suit les mouvements de la photo dans la scène.

## Règles

- Le suivi se rapporte à **l'image de la vidéo**, pas à la scène : déplacer, agrandir, couper, ralentir, incliner ou encadrer
  la vidéo ne le casse pas. Une vidéo coupée en deux reste suivie sur ses deux morceaux.
- Supprimer ou remplacer la vidéo laisse le calque là où il était, sans suivi.
- Même vidéo, mêmes points : même résultat, sur tout ordinateur. Rien n'est ajouté au fichier du projet que les points posés.
- Un ancien projet donne exactement la même image.

## Approches

1. **Un suivi fait pour un point** — retenu : l'image est regardée quatre à sept fois plus finement que pour le pinceau, dans
   un petit carré autour du point. On compare toujours à l'aspect de départ, ce qui empêche de glisser lentement à côté.
2. Reprendre le suivi du pinceau : déjà là, mais il travaille sur 192 points de large. Une voiture vue du ciel y tient sur
   trois ou quatre points, et la route l'emporte.
3. Un modèle appris : plus solide quand l'objet change beaucoup d'aspect, mais des dizaines de mégaoctets de plus et un
   calcul bien plus long sur un ordinateur sans carte graphique.

Pour garder le résultat : les points posés dans le projet, le trajet recalculé ou relu à côté des copies légères (retenu),
plutôt que des centaines d'images clés qui casseraient dès qu'on coupe ou ralentit la vidéo.

Pour l'étiquette : un seul calque (retenu), plutôt que quatre calques à garder ensemble.

## Limites annoncées

Un objet minuscule, très rapide, très flou ou qui change complètement d'aspect demandera une correction à la main.

## Non prévu

Suivre une surface en perspective (remplacer un écran), reconnaître un objet tout seul, stabiliser une vidéo.

## Ce qui serait un échec

- Un point qui glisse à côté de l'objet sans que rien ne le dise.
- Une étiquette qui tremble sur un objet immobile.
- Un aperçu qui ne montre pas la même chose que l'export.
- Devoir refaire le suivi après avoir coupé ou déplacé la vidéo.
