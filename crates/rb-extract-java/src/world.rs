//! Every class an extraction knows: the analysed ones, and what their references lead to in the
//! jars of the build and in the JDK.
//!
//! - Plan: [0006, Step 3](../../../docs/plans/pending/0006-java-archunit.md#step-3-attribution-edge-projection-the-java-code-layer-defaults-and-the-receipt-6b)
//! - Requirement: [FR-EXT-JV-02](../../../docs/prd.md#fr-ext-jv-02)
//! - Decision: [ADR-0035](../../../docs/adr/0035-referenced-types-in-the-code-layer.md)
//!
//! A name is looked up in the module that refers to it, then in the modules that one depends on,
//! then in the rest of the build; then among the JDK's types, the build's jars, and the JDK's
//! packages. The JDK's types come before the jars, as a class loader has it, and its packages
//! after them, because a jar may add classes to a package such as `javax.annotation`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

use rayon::prelude::*;
use rb_model::{Attribution, Warning};

use crate::classfile::{ClassFile, read_class};
use crate::discover::JarRef;
use crate::jar::Jar;
use crate::jdk::{Jdk, package_of};

/// Where an analysed class came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// A module of the build, by index, and whether from its tests.
    Module(usize, bool),
    /// An analysed jar, by index.
    Jar(usize),
}

/// An analysed class.
#[derive(Debug)]
pub struct Loaded {
    /// The class.
    pub class: ClassFile,
    /// Where it came from.
    pub owner: Owner,
    /// Its source file, relative to the root.
    pub file: Option<String>,
    /// How the file was found; `None` when it was not looked for (a class in a jar).
    pub attribution: Option<Attribution>,
    /// Known, and left out of the graph: another language's, or outside
    /// `languages.java.packages`.
    pub left_out: bool,
}

/// Where a name leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place<'w> {
    /// To an analysed class, by index.
    Analysed(usize),
    /// To a jar of the build.
    Jar(&'w JarRef),
    /// To the JDK.
    Jdk,
    /// Nowhere.
    Nowhere,
}

/// Every known class.
pub struct World<'a> {
    /// The analysed classes, in the order of their owners and names.
    pub loaded: Vec<Loaded>,
    /// The JDK.
    pub jdk: Jdk,
    /// The analysed jars.
    pub analysed_jars: &'a [JarRef],
    /// Per module, the indices of the modules it depends on.
    refs: Vec<BTreeSet<usize>>,
    by_name: HashMap<String, Vec<usize>>,
    /// The build's jars, each file once.
    jars: Vec<&'a JarRef>,
    in_jars: HashMap<String, usize>,
    /// What was read to describe what the analysed classes refer to.
    described: HashMap<String, ClassFile>,
}

type OpenJar = Jar<BufReader<File>>;

fn open(path: &PathBuf) -> Result<OpenJar, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    Jar::open(BufReader::new(file)).map_err(|e| e.to_string())
}

impl<'a> World<'a> {
    /// The classes `loaded`, with `jars` to describe what they refer to. A jar that cannot be
    /// read is a warning, and what it holds is unresolved.
    pub fn new(
        loaded: Vec<Loaded>,
        refs: Vec<BTreeSet<usize>>,
        analysed_jars: &'a [JarRef],
        jars: impl Iterator<Item = &'a JarRef>,
        jdk: Jdk,
        warnings: &mut Vec<Warning>,
    ) -> Self {
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::with_capacity(loaded.len());
        for (index, class) in loaded.iter().enumerate() {
            by_name
                .entry(class.class.name.clone())
                .or_default()
                .push(index);
        }
        let mut distinct: BTreeMap<(String, &PathBuf), &JarRef> = BTreeMap::new();
        for jar in jars {
            distinct.entry((jar.name(), &jar.path)).or_insert(jar);
        }
        let jars: Vec<&JarRef> = distinct.into_values().collect();
        let listed: Vec<Result<Vec<String>, String>> = jars
            .par_iter()
            .map(|jar| open(&jar.path).map(|j| j.classes()))
            .collect();
        let mut in_jars = HashMap::new();
        for (index, classes) in listed.into_iter().enumerate() {
            match classes {
                Ok(classes) => {
                    for class in classes {
                        in_jars.entry(class).or_insert(index);
                    }
                }
                Err(reason) => warnings.push(Warning::about(
                    &jars[index].path,
                    format!("{reason}; the types it holds are unresolved"),
                )),
            }
        }
        Self {
            loaded,
            jdk,
            analysed_jars,
            refs,
            by_name,
            jars,
            in_jars,
            described: HashMap::new(),
        }
    }

    /// How many jars there are to describe references from.
    pub fn jar_count(&self) -> usize {
        self.jars.len()
    }

    /// The analysed class `name` means where `from` uses it.
    pub fn analysed(&self, from: Owner, name: &str) -> Option<usize> {
        let found = self.by_name.get(name)?;
        if let [only] = found[..] {
            return Some(only);
        }
        let distance = |index: &usize| match (from, self.loaded[*index].owner) {
            (Owner::Module(a, test), Owner::Module(b, other)) => {
                let away = if a == b {
                    0
                } else if self.refs[a].contains(&b) {
                    1
                } else {
                    2
                };
                // Tests see their own classes first; main code never means a test's.
                (away, other != test && (other || a == b), *index)
            }
            (a, b) => (if a == b { 0 } else { 3 }, false, *index),
        };
        found.iter().copied().min_by_key(distance)
    }

    /// Where `name` leads from `from`.
    pub fn place(&self, from: Owner, name: &str) -> Place<'a> {
        if let Some(index) = self.analysed(from, name) {
            return Place::Analysed(index);
        }
        if self.jdk.has_class(name) {
            return Place::Jdk;
        }
        if let Some(jar) = self.in_jars.get(name) {
            return Place::Jar(self.jars[*jar]);
        }
        if self.jdk.has_package(package_of(name)) {
            return Place::Jdk;
        }
        Place::Nowhere
    }

    /// What is known of a class, from wherever it is.
    pub fn class(&self, from: Owner, name: &str) -> Option<&ClassFile> {
        match self.analysed(from, name) {
            Some(index) => Some(&self.loaded[index].class),
            None => self.described.get(name),
        }
    }

    /// Reads what is known of `names`, and of every supertype and annotation type they lead to.
    pub fn describe(&mut self, names: BTreeSet<String>, warnings: &mut Vec<Warning>) {
        let mut open_jars: HashMap<usize, Option<OpenJar>> = HashMap::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut queue: Vec<String> = names.into_iter().collect();
        while let Some(name) = queue.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            let class = if let Some(found) = self.by_name.get(&name) {
                self.loaded[found[0]].class.clone()
            } else if let Some(class) = self.jdk.class(&name) {
                class
            } else if let Some(index) = self.in_jars.get(&name).copied() {
                let path = &self.jars[index].path;
                let jar = open_jars.entry(index).or_insert_with(|| open(path).ok());
                let read = match jar.as_mut().map(|j| j.class(&name)) {
                    Some(Ok(Some(bytes))) => read_class(&bytes).map_err(|e| e.to_string()),
                    Some(Err(error)) => Err(error.to_string()),
                    Some(Ok(None)) | None => continue,
                };
                match read {
                    Ok(mut class) => {
                        // Only what describes the type is kept.
                        for method in &mut class.methods {
                            method.body = None;
                        }
                        class
                    }
                    Err(reason) => {
                        warnings.push(Warning::about(path, format!("{name}: {reason}")));
                        continue;
                    }
                }
            } else {
                continue;
            };
            queue.extend(class.super_class.iter().chain(&class.interfaces).cloned());
            if class.access & crate::classfile::flags::ANNOTATION != 0 {
                queue.extend(class.annotations.iter().map(|a| a.ty.clone()));
            }
            if !self.by_name.contains_key(&name) {
                self.described.insert(name, class);
            }
        }
    }

    /// The superclasses of a class, nearest first, as far as they are known, and every interface
    /// they and it implement, directly or not, by name.
    pub fn supertypes(&self, from: Owner, class: &ClassFile) -> (Vec<String>, Vec<String>) {
        let mut classes: Vec<String> = Vec::new();
        let mut interfaces: BTreeSet<String> = BTreeSet::new();
        let mut queue: Vec<String> = class.interfaces.clone();
        let mut next = class.super_class.clone();
        while let Some(name) = next {
            // A class file can name itself; the JVM refuses it and so does the walk.
            if name == class.name || classes.contains(&name) {
                break;
            }
            let known = self.class(from, &name);
            queue.extend(known.into_iter().flat_map(|c| c.interfaces.iter().cloned()));
            next = known.and_then(|c| c.super_class.clone());
            classes.push(name);
        }
        while let Some(name) = queue.pop() {
            if name != class.name
                && interfaces.insert(name.clone())
                && let Some(known) = self.class(from, &name)
            {
                queue.extend(known.interfaces.iter().cloned());
            }
        }
        (classes, interfaces.into_iter().collect())
    }

    /// The class that declares the field `name`, looking from `owner` up: the class itself, its
    /// interfaces, then its superclass (JVMS § 5.4.3.2).
    pub fn field_owner(&self, from: Owner, owner: &str, name: &str) -> Option<String> {
        let mut queue = vec![owner.to_owned()];
        let mut seen = BTreeSet::new();
        while let Some(current) = queue.pop() {
            if !seen.insert(current.clone()) {
                continue;
            }
            let class = self.class(from, &current)?;
            if class.fields.iter().any(|f| f.name == name) {
                return Some(current);
            }
            queue.extend(class.super_class.clone());
            queue.extend(class.interfaces.iter().rev().cloned());
        }
        None
    }

    /// The class that declares a method, looking from `owner` up: the class and its
    /// superclasses, then the interfaces (JVMS § 5.4.3.3). `None` when a type on the way is not
    /// known, because it might be there.
    pub fn method_owner(
        &self,
        from: Owner,
        owner: &str,
        name: &str,
        descriptor: &str,
    ) -> Option<String> {
        let start = self.class(from, owner)?;
        let has = |class: &ClassFile| {
            class
                .methods
                .iter()
                .any(|m| m.name == name && m.descriptor == descriptor)
        };
        if has(start) {
            return Some(owner.to_owned());
        }
        let (classes, interfaces) = self.supertypes(from, start);
        for candidate in classes.iter().chain(&interfaces) {
            if has(self.class(from, candidate)?) {
                return Some(candidate.clone());
            }
        }
        None
    }
}
