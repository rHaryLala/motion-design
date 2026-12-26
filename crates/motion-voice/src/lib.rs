//! Les données du moteur d'écoute, préparées par `tools/voix.py`, qui décrit leur format. Elles sont à part pour que
//! le reste du logiciel se compile vite.

pub static PIECES: [&[u8]; 6] = [
    include_bytes!("../pieces/voix-1.bin"),
    include_bytes!("../pieces/voix-2.bin"),
    include_bytes!("../pieces/voix-3.bin"),
    include_bytes!("../pieces/voix-4.bin"),
    include_bytes!("../pieces/voix-5.bin"),
    include_bytes!("../pieces/voix-6.bin"),
];
