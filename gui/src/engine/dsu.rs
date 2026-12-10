//! 并查集 + 连通性判断（原理图"网"的合并/断线检测）。

#[derive(Debug, Default, Clone)]
pub struct UnionFind {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl UnionFind {
    pub fn new(n: usize) -> Self {
        Self { parent: (0..n).collect(), rank: vec![0; n] }
    }
    pub fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }
    pub fn union(&mut self, a: usize, b: usize) -> bool {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra == rb {
            return false;
        }
        if self.rank[ra] < self.rank[rb] {
            self.parent[ra] = rb;
        } else if self.rank[ra] > self.rank[rb] {
            self.parent[rb] = ra;
        } else {
            self.parent[rb] = ra;
            self.rank[ra] += 1;
        }
        true
    }
    pub fn connected(&mut self, a: usize, b: usize) -> bool {
        self.find(a) == self.find(b)
    }
}

/// 网表连通性：引脚引用 → 网；支持"连上后两网合并"的查询。
pub struct Connectivity {
    nets: Vec<Vec<String>>,
    uf: UnionFind,
    index: std::collections::HashMap<String, usize>,
}

impl Connectivity {
    pub fn from_nets(nets: &std::collections::BTreeMap<String, Vec<String>>) -> Self {
        let mut index = std::collections::HashMap::new();
        let mut members: Vec<String> = Vec::new();
        for refs in nets.values() {
            for r in refs {
                if !index.contains_key(r) {
                    index.insert(r.clone(), members.len());
                    members.push(r.clone());
                }
            }
        }
        let mut uf = UnionFind::new(members.len());
        for refs in nets.values() {
            let ids: Vec<usize> = refs.iter().filter_map(|r| index.get(r).copied()).collect();
            for w in ids.windows(2) {
                uf.union(w[0], w[1]);
            }
        }
        let nets = nets.values().cloned().collect();
        Self { nets, uf, index }
    }

    pub fn connected(&mut self, a: &str, b: &str) -> bool {
        match (self.index.get(a), self.index.get(b)) {
            (Some(&ia), Some(&ib)) => self.uf.connected(ia, ib),
            _ => false,
        }
    }

    pub fn same_net(&self, a: &str, b: &str) -> bool {
        self.nets.iter().any(|refs| refs.iter().any(|r| r == a) && refs.iter().any(|r| r == b))
    }
}
