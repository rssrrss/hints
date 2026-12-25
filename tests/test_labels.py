import unittest
from hintslib import labels

class LabelsTest(unittest.TestCase):
    def test_lengths(self):
        n = len(labels.LINKS)
        for count, length in ((1, 1), (n, 1), (n + 1, 2), (n * n, 2), (n * n + 1, 3)):
            self.assertEqual({len(l) for l in labels.make(count)}, {length}, count)

    def test_unique_and_prefix_free(self):
        labs = labels.make(300)
        self.assertEqual(len(set(labs)), 300)
        self.assertFalse(any(a != b and b.startswith(a) for a in labs for b in labs))

if __name__ == "__main__":
    unittest.main()
