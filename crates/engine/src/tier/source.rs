use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Source<'a> {
    Directory(&'a Path),
    Pool(&'a Path),
    Code(&'a Path),
}

impl<'a> Source<'a> {
    pub fn path(self) -> &'a Path {
        match self {
            Self::Directory(path) | Self::Pool(path) | Self::Code(path) => path,
        }
    }

    pub fn attach(self, root: &Path) -> Result<Tier> {
        let mut tier = Tier::open(self.path())?;
        tier.check_root(root)?;
        if !matches!(self, Self::Directory(_)) {
            let pool = Pool::open(&tier, root, matches!(self, Self::Code(_)))?;
            Arc::get_mut(&mut tier.0).expect("new binding").pool = Some(Arc::new(pool));
        }
        Ok(tier)
    }
}
