// Test-only clock injection: leave all other behavior unchanged.
Date.now = () => Number(process.env.GC_ORACLE_NOW);
