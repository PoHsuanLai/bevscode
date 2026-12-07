# Gutter icons

Iconoir icons (see `LICENSE-ICONOIR`). The `.svg` files are the sources;
the gutter loads the `.png` files, which are the SVGs baked white at
32x32 so `ImageNode::color` can tint them. 32 px is about twice the size
they're drawn at: sharp on a 2x display, and sampled down at most 2:1
otherwise (further, without mipmaps, thin strokes break up into dots). To rebake:

```sh
for f in *.svg; do
  sed 's/currentColor/#fff/g' "$f" > /tmp/"$f"
  magick -background none -density 128 /tmp/"$f" -resize 32x32 \
    -gravity center -extent 32x32 PNG32:"${f%.svg}.png"
done
```
