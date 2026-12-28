package com.shop.core;

import com.vendor.Component;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;

/** A meta-annotated annotation, with a member of every kind. */
@Component("audited")
@Retention(RetentionPolicy.RUNTIME)
public @interface Audited {
    String by() default "";

    String[] value() default {};

    Status status() default Status.OPEN;

    Class<?> type() default Object.class;

    int level() default 0;
}
