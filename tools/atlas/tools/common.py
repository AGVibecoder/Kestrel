"""Shared helpers and paths.

Paths come from the environment, so nothing machine-specific is in the code:
  ATLAS_GAME_DIR   the game folder (holds shaders.rpf, levels.rpf)
  ATLAS_LEONIDA    Leonida's tools folder (world_index.py, shader_carve.py)
"""
import os, sys


def game_file(name):
    d = os.environ.get('ATLAS_GAME_DIR')
    if not d:
        sys.exit('set ATLAS_GAME_DIR to the game folder (the one holding shaders.rpf and levels.rpf)')
    return os.path.join(d, name)


def leonida():
    d = os.environ.get('ATLAS_LEONIDA')
    if not d or not os.path.exists(os.path.join(d, 'world_index.py')):
        sys.exit("set ATLAS_LEONIDA to Leonida's tools folder (it holds world_index.py)")
    if d not in sys.path:
        sys.path.insert(0, d)
    return d


def joaat(s):
    """Jenkins one-at-a-time hash of the lowercased name (the engine's name hash)."""
    h = 0
    for c in s.lower().encode():
        h = (h + c) & 0xFFFFFFFF; h = (h + (h << 10)) & 0xFFFFFFFF; h ^= h >> 6
    h = (h + (h << 3)) & 0xFFFFFFFF; h ^= h >> 11
    return (h + (h << 15)) & 0xFFFFFFFF
