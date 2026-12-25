"""Short labels for hint targets."""
from itertools import product

LINKS = "asdfghjklqwertyuiop"

def make(count, alphabet=LINKS):
    """`count` labels of one fixed length (1, 2 or 3 letters), so none is a prefix of another."""
    n = 1 if count <= len(alphabet) else 2 if count <= len(alphabet) ** 2 else 3
    return ["".join(c) for c in product(alphabet, repeat=n)][:count]
