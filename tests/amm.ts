import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { Amm } from "../target/types/amm";

describe("amm", () => {
  anchor.setProvider(anchor.AnchorProvider.env());
  const program = anchor.workspace.amm as Program<Amm>;

  it("Has the correct program ID", async () => {
    const programId = program.programId;
    console.log("Program ID:", programId.toString());
  });
});
});
