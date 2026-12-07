# Gutter icons

Iconoir icons (see `LICENSE-ICONOIR`). The `.svg` files are the sources;
the gutter loads the `.png` files, which are the SVGs baked white at
96x96 so `ImageNode::color` can tint them. To rebake:

```sh
for f in *.svg; do
  sed 's/currentColor/#fff/g' "$f" > /tmp/"$f"
  magick -background none -density 384 /tmp/"$f" -resize 96x96 \
    -gravity center -extent 96x96 PNG32:"${f%.svg}.png"
done
```
