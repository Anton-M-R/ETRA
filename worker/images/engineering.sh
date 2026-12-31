#!/bin/bash
# Headless KiCad 10, NumPy, SciPy and CadQuery. Runs as root with network access.
# KiCad comes from its live release PPA. `setup` records the exact versions.
set -euxo pipefail
add-apt-repository -y ppa:kicad/kicad-10.0-releases
apt-get update
apt-get install -y --no-install-recommends kicad python3-numpy python3-scipy python3-venv libgl1 libxrender1

# CadQuery has no wheels for the system Python.
python3 -m venv /opt/uv
/opt/uv/bin/pip install uv==0.9.7
export UV_PYTHON_INSTALL_DIR=/opt/python
/opt/uv/bin/uv venv --python 3.12 /opt/cad
/opt/uv/bin/uv pip install --python /opt/cad/bin/python cadquery==2.8.0
printf '#!/bin/sh\nexec /opt/cad/bin/python "$@"\n' > /usr/local/bin/cad-python
chmod 755 /usr/local/bin/cad-python

# Fail the build if a tool cannot start.
kicad-cli version
cad-python -c 'import cadquery; print(cadquery.__version__, cadquery.Workplane().box(1, 1, 1).val().Volume())'
python3 -c 'import numpy, scipy; print(numpy.__version__, scipy.__version__)'
apt-get clean
