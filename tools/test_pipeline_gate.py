from pathlib import Path
import tempfile
import unittest
import zlib
from pipeline_gate import verify


class Gate(unittest.TestCase):
    def test_accept_and_reject(self):
        with tempfile.TemporaryDirectory() as d:
            engine = Path(d)/"engine.exe"
            engine.write_bytes(b"sample")
            begin = f"kestrel pipeline audit begin keep=true variants=10342 engine_crc={zlib.crc32(b'sample')}\ngameplay presented\n"
            stats = 'kestrel pipeline totals phase="sample" loads=0 compiles=0 failed=0\n'
            report = "2000 draws/frame; dropped per frame: 0 without a host pipeline (0 being made)\n"
            valid = begin + (report+stats)*12 + stats.replace("sample","end")
            verify(valid,engine)
            for log in ["", valid+valid, valid.replace("variants=10342","variants=10341"),
                        valid.replace("keep=true","keep=false"), valid.replace("2000 draws","50 draws"),
                        valid.replace("phase=\"end\"",""), valid.replace("compiles=0","compiles=1"),
                        valid.replace("loads=0","loads=1"), valid.replace("failed=0","failed=1"),
                        valid.replace("0 being","1 being"), valid+"kestrel runtime pipeline",
                        valid+"kestrel pipeline wait",valid.replace("gameplay presented","")]:
                with self.assertRaises(ValueError):
                    verify(log,engine)
            engine.write_bytes(b"another build")
            with self.assertRaises(ValueError):
                verify(valid,engine)


if __name__ == "__main__":
    unittest.main()
