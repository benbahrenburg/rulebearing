import java.io.File;
import java.io.IOException;
import java.lang.annotation.Annotation;
import java.lang.reflect.Modifier;
import java.net.URI;
import java.nio.file.FileSystem;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Enumeration;
import java.util.List;
import java.util.TreeSet;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;
import java.util.stream.Stream;

/**
 * Prints what rb-extract-java knows of the JDK it runs on: its packages, or its public java.* and
 * javax.* types. Written for Java 8, so one class file runs on every JDK that is snapshotted.
 */
public final class JdkSnapshot {
    public static void main(String[] args) throws IOException {
        TreeSet<String> classes = classes();
        if ("packages".equals(args[0])) {
            TreeSet<String> packages = new TreeSet<>();
            for (String name : classes) {
                if (name.contains(".")) {
                    packages.add(name.substring(0, name.lastIndexOf('.')));
                }
            }
            packages.forEach(System.out::println);
            return;
        }
        for (String name : classes) {
            if (name.startsWith("java.") || name.startsWith("javax.")) {
                describe(name);
            }
        }
    }

    /** Every class of the running JDK, by its binary name. */
    private static TreeSet<String> classes() throws IOException {
        TreeSet<String> found = new TreeSet<>();
        String boot = System.getProperty("sun.boot.class.path");
        if (boot != null) {
            List<File> jars = new ArrayList<>();
            for (String entry : boot.split(File.pathSeparator)) {
                jars.add(new File(entry));
            }
            File[] extensions = new File(System.getProperty("java.home"), "lib/ext").listFiles();
            Collections.addAll(jars, extensions == null ? new File[0] : extensions);
            for (File jar : jars) {
                if (jar.isFile() && jar.getName().endsWith(".jar")) {
                    try (JarFile file = new JarFile(jar)) {
                        for (Enumeration<JarEntry> e = file.entries(); e.hasMoreElements(); ) {
                            add(found, e.nextElement().getName());
                        }
                    }
                }
            }
            return found;
        }
        FileSystem jrt = FileSystems.getFileSystem(URI.create("jrt:/"));
        Path modules = jrt.getPath("/modules");
        try (Stream<Path> files = Files.walk(modules)) {
            files.filter(p -> p.getNameCount() > 2)
                    .forEach(p -> add(found, p.subpath(2, p.getNameCount()).toString()));
        }
        return found;
    }

    private static void add(TreeSet<String> found, String entry) {
        if (entry.endsWith(".class") && !entry.endsWith("module-info.class") && !entry.startsWith("META-INF")) {
            found.add(entry.substring(0, entry.length() - ".class".length()).replace('/', '.'));
        }
    }

    /** One line: name, kind and flags, superclass, interfaces, annotations; tab-separated. */
    private static void describe(String name) {
        Class<?> type;
        try {
            type = Class.forName(name, false, ClassLoader.getSystemClassLoader());
        } catch (ClassNotFoundException | LinkageError e) {
            return;
        }
        for (Class<?> c = type; c != null; c = c.getEnclosingClass()) {
            if (!Modifier.isPublic(c.getModifiers()) && !Modifier.isProtected(c.getModifiers())) {
                return;
            }
        }
        if (type.isAnonymousClass() || type.isLocalClass()) {
            return;
        }
        int modifiers = type.getModifiers();
        String kind = type.isAnnotation() ? "@" : type.isInterface() ? "i" : type.isEnum() ? "e" : "c";
        String flags = (Modifier.isAbstract(modifiers) ? "a" : "") + (Modifier.isFinal(modifiers) ? "f" : "")
                + (Modifier.isStatic(modifiers) ? "s" : "") + (Modifier.isProtected(modifiers) ? "p" : "");
        List<String> annotations = new ArrayList<>();
        if (type.isAnnotation()) {
            for (Annotation annotation : type.getAnnotations()) {
                annotations.add(annotation.annotationType().getName());
            }
            Collections.sort(annotations);
        }
        Class<?> parent = type.getSuperclass();
        List<String> interfaces = new ArrayList<>();
        for (Class<?> each : type.getInterfaces()) {
            interfaces.add(each.getName());
        }
        System.out.println(String.join("\t", name, kind + flags, parent == null ? "" : parent.getName(),
                String.join(",", interfaces), String.join(",", annotations)));
    }

    private JdkSnapshot() {}
}
